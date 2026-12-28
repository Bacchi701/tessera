//! El bloc de notas de principio a fin, con el programa de verdad, el ratón, el teclado, el portapapeles
//! y las ventanas de Windows para abrir y guardar.
#![cfg(windows)]

#[path = "../../app/tests/comun/mod.rs"]
mod comun;

use comun::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;
use tessera_app::clipboard;
use tessera_app::win::{self, hwnd, id};
use tessera_core::config::DEFAULT;
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Globalization::{ISpellChecker2, ISpellCheckerFactory, SpellCheckerFactory};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, Interface, PWSTR, w};

/// La pestaña que se ve.
fn tab(v: &Value) -> &Value {
    &v["tabs"][v["at"].as_u64().unwrap() as usize]
}

fn names(v: &Value) -> Vec<&str> {
    v["tabs"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect()
}

/// Espera a que lo escrito sea eso.
fn says(n: &Aparte, text: &str) {
    n.when(&format!("«{text}»"), |v| tab(v)["text"] == text);
}

fn copied(text: &str) {
    until(&format!("copiado «{text}»"), || clipboard::paste(HWND::default(), usize::MAX) == text);
}

/// Los elementos del menú abierto, si lo hay.
fn items(v: &Value) -> Vec<&str> {
    v["menu"].as_array().map_or(vec![], |m| m.iter().map(|i| i["text"].as_str().unwrap()).collect())
}

/// La ventana con la que Windows pregunta algo delante de esta.
fn dialog(n: &Aparte) -> HWND {
    let is_its =
        |h: &HWND| win::class(*h) == "#32770" && unsafe { GetWindow(*h, GW_OWNER) }.is_ok_and(|o| id(o) == n.hwnd);
    let mut got = None;
    until("la ventana de Windows", || {
        got = win::top_level().into_iter().find(is_its).filter(|h| visible(id(*h)) && front() == id(*h));
        got.is_some()
    });
    wait(500);
    got.unwrap()
}

/// Escribe un nombre en una de esas ventanas y lo acepta.
fn answer(n: &Aparte, path: &Path) {
    chord(&[VK_CONTROL, VK_A]);
    write(&path.display().to_string());
    tap(VK_RETURN);
    n.when("contestada", |v| v["errands"] == 0);
    until("otra vez delante", || front() == n.hwnd);
}

/// Qué carpeta se ve en una de abrir o de guardar.
fn folder_of(h: HWND) -> String {
    unsafe extern "system" fn each(h: HWND, to: LPARAM) -> BOOL {
        let all = to.0 as *mut Vec<HWND>;
        unsafe { (*all).push(h) };
        true.into()
    }
    let mut all = vec![];
    let _ = unsafe { EnumChildWindows(Some(h), Some(each), LPARAM(&raw mut all as isize)) };
    let is_its = |h: &HWND| unsafe { GetParent(*h) }.is_ok_and(|p| win::class(p) == "Breadcrumb Parent");
    text_of(all.into_iter().find(is_its).unwrap())
}

/// Un sitio de la hoja, en columnas y renglones desde el principio, que es donde está el cursor.
fn spots(n: &Aparte) -> impl Fn(f32, f32) -> (i32, i32) + use<> {
    let r = rect(&n.view()["caret"]);
    move |column, row| ((r.x as f32 + column * 8.064) as i32, (r.y as f32 + (row + 0.5) * r.h as f32) as i32)
}

struct Place(PathBuf);

impl Place {
    fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        std::fs::write(&path, bytes).unwrap();
        path
    }
    fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

#[test]
fn se_escribe_se_guarda_y_se_recuerda() {
    // La carpeta es de la prueba: se abre y se cierra varias veces con ella.
    let dir = std::env::temp_dir().join(format!("notas-prueba-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = Place(dir);
    dir.put("tessera.toml", DEFAULT.as_bytes());
    // SAFETY: es la única prueba de este ejecutable y aún no hay más hilos.
    unsafe {
        std::env::set_var("TESSERA_CONFIG_DIR", &dir.0);
        std::env::set_var("TESSERA_STATE_DIR", &dir.0);
    }

    let n = Aparte::notas(DEFAULT, None);
    let v = n.when("una hoja en blanco", |v| v["title"] == "Sin título - Bloc de notas" && v["front"] == true);
    assert_eq!((front(), &v["tabs"].as_array().unwrap().len()), (n.hwnd, &1));
    corregir(&n);
    escribir(&n);
    menus(&n);
    guardar(&n, &dir);
    imprimir(&n, &dir);
    let n = varias(n, &dir);
    let n = recordar(n, &dir);
    drop(n);

    // Lo de las ventanas de Windows solo lo carga quien pregunta.
    let own = std::fs::read(exe("tessera-notas.exe")).unwrap();
    assert!(!own.windows(12).any(|w| w.eq_ignore_ascii_case(b"comdlg32.dll")));
    // Lo que se escribe no queda en el registro, ni dónde.
    let log = std::fs::read_to_string(dir.at("tessera.log")).unwrap_or_default();
    println!("--- registro\n{log}");
    for word in ["ñandú", "uno.txt", "notas-prueba"] {
        assert!(!log.contains(word), "{log}");
    }
    std::fs::remove_dir_all(&dir.0).unwrap();
}

/// Lo mal escrito, con los diccionarios que tenga Windows: en la máquina de las pruebas, los de inglés.
fn corregir(n: &Aparte) {
    let wrong = |what: &str, all: Value| {
        n.when(what, |v| v["wrong"] == all);
    };
    write("This sentense is is wrong ");
    let start = Instant::now();
    wrong("lo subrayado", json!(["sentense", "is"]));
    println!("subrayado en {:?}", start.elapsed());
    wait(100);
    capture("n-corrector");
    chord(&[VK_CONTROL, VK_HOME]);
    n.when("al principio", |v| v["picked"] == json!([0, 0]));
    let spot = spots(n);
    let right = |column: f32| {
        let (x, y) = spot(column, 0.0);
        right_click(x, y);
        let start = Instant::now();
        let v = n.when("el menú", |v| v["menu"].is_array());
        println!("en {:?}: {:?}", start.elapsed(), items(&v));
        wait(300);
        v
    };
    assert!(items(&right(8.5)).contains(&"Añadir al diccionario"));
    capture("n-sugerencias");
    n.choose("sentence");
    says(n, "This sentence is is wrong ");
    assert_eq!(items(&right(18.0))[0], "Quitar la repetida");
    n.choose("Quitar la repetida");
    says(n, "This sentence is wrong ");
    wrong("todo bien", json!([]));

    chord(&[VK_CONTROL, VK_END]);
    write("tesserxq asdfqx");
    // La que se está escribiendo aún puede acabar bien, pero ya se sabe.
    wrong("las dos", json!(["tesserxq", "asdfqx"]));
    tap(VK_APPS);
    let v = n.when("el menú, con el teclado", |v| v["menu"].is_array());
    println!("{:?}", items(&v));
    n.choose("Omitir");
    wrong("solo una", json!(["tesserxq"]));
    right(25.0);
    n.choose("Añadir al diccionario");
    wrong("ninguna", json!([]));
    // Es el de Windows, y vale para todos los programas.
    until("en el diccionario", || is_learnt("tesserxq"));

    chord(&[VK_CONTROL, VK_END]);
    write(" qwxerty ");
    wrong("otra", json!(["qwxerty"]));
    for (is_on, all) in [(false, json!([])), (true, json!(["qwxerty"]))] {
        chord(&[VK_MENU, VK_V]);
        n.when("«Ver»", |v| v["menu"].is_array());
        n.choose("Corrector ortográfico");
        n.when("encendido o apagado", |v| v["spelled"] == is_on && v["wrong"] == all);
    }
    chord(&[VK_CONTROL, VK_A]);
    tap(VK_DELETE);
    says(n, "");
    // Lo que se añade se queda para siempre: la prueba tiene que poder repetirse en la misma máquina.
    forget("tesserxq");
    until("fuera del diccionario", || !is_learnt("tesserxq"));
}

/// Si se ha añadido una palabra al diccionario de Windows.
fn is_learnt(word: &str) -> bool {
    let own = PathBuf::from(std::env::var("APPDATA").unwrap()).join(r"Microsoft\Spelling");
    let has = |dir: std::fs::DirEntry| {
        let all = std::fs::read(dir.path().join("default.dic")).unwrap_or_default();
        let all: Vec<u16> = all.as_chunks().0.iter().map(|b| u16::from_le_bytes(*b)).collect();
        String::from_utf16_lossy(&all).contains(word)
    };
    std::fs::read_dir(own).is_ok_and(|d| d.flatten().any(has))
}

/// La quita en todas las lenguas: la carpeta en la que está no se llama como ninguna.
fn forget(word: &str) {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let all: ISpellCheckerFactory =
        unsafe { CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let langs = unsafe { all.SupportedLanguages() }.unwrap();
    loop {
        let mut lang = [PWSTR::null()];
        let _ = unsafe { langs.Next(&mut lang, None) };
        if lang[0].is_null() {
            return;
        }
        let checker = unsafe { all.CreateSpellChecker(lang[0]) }.unwrap();
        let _ = unsafe { checker.cast::<ISpellChecker2>().unwrap().Remove(&HSTRING::from(word)) };
        unsafe { CoTaskMemFree(Some(lang[0].0.cast())) };
    }
}

/// Teclado, ratón y portapapeles.
fn escribir(n: &Aparte) {
    write("Hola, ñandú 😀");
    tap(VK_RETURN);
    tap(VK_TAB);
    write("fin");
    says(n, "Hola, ñandú 😀\r\n\tfin");
    assert_eq!(n.view()["title"], "*Hola, ñandú 😀 - Bloc de notas");
    capture("n-escrito");
    chord(&[VK_CONTROL, VK_SHIFT, VK_LEFT]);
    chord(&[VK_CONTROL, VK_C]);
    copied("fin");
    chord(&[VK_CONTROL, VK_X]);
    says(n, "Hola, ñandú 😀\r\n\t");
    clipboard::copy(HWND::default(), "uno\ndos\r\ntres");
    chord(&[VK_CONTROL, VK_V]);
    says(n, "Hola, ñandú 😀\r\n\tuno\r\ndos\r\ntres");
    for _ in 0..2 {
        chord(&[VK_CONTROL, VK_Z]);
    }
    says(n, "Hola, ñandú 😀\r\n\tfin");
    chord(&[VK_CONTROL, VK_A]);
    tap(VK_DELETE);
    says(n, "");

    // Con el ratón: arrastrar, dos clics en una palabra y tres en un párrafo.
    write("una casa con patio");
    chord(&[VK_CONTROL, VK_HOME]);
    n.when("al principio", |v| v["picked"] == json!([0, 0]));
    let spot = spots(n);
    let at = |column: f32| spot(column, 0.0);
    let (from, to, word) = (at(4.0), at(8.0), at(10.5));
    glide(from);
    press(MOUSEEVENTF_LEFTDOWN);
    glide(to);
    press(MOUSEEVENTF_LEFTUP);
    n.when("«casa»", |v| v["picked"] == json!([4, 8]));
    capture("n-elegido");
    click(word.0, word.1);
    n.when("el cursor", |v| v["picked"][0] == v["picked"][1]);
    wait(800);
    click(word.0, word.1);
    click(word.0, word.1);
    n.when("«con»", |v| v["picked"] == json!([9, 12]) || v["picked"] == json!([9, 13]));
    println!("dos clics: {}", n.view()["picked"]);
    click(word.0, word.1);
    n.when("el párrafo", |v| v["picked"] == json!([0, 18]));
    // Lo elegido se lleva a otro sitio.
    wait(800);
    click(word.0, word.1);
    wait(800);
    glide(from);
    press(MOUSEEVENTF_LEFTDOWN);
    glide(at(9.0));
    press(MOUSEEVENTF_LEFTUP);
    n.when("«casa »", |v| v["picked"] == json!([4, 9]));
    glide(at(6.0));
    press(MOUSEEVENTF_LEFTDOWN);
    glide(at(0.0));
    press(MOUSEEVENTF_LEFTUP);
    says(n, "casa una con patio");

    // La rueda con Ctrl acerca.
    key(VK_CONTROL, true);
    for zoom in [110, 120] {
        wheel(-1.0);
        n.when("más grande", |v| v["zoom"] == zoom);
    }
    key(VK_CONTROL, false);
    chord(&[VK_CONTROL, VK_0]);
    n.when("como estaba", |v| v["zoom"] == 100);
}

/// Los menús, con el teclado y con el ratón, y la barra de buscar.
fn menus(n: &Aparte) {
    chord(&[VK_MENU, VK_A]);
    let v = n.when("«Archivo»", |v| v["menu"].is_array());
    assert_eq!((items(&v)[0], &v["menu_of"]), ("Nueva pestaña", &json!("File")));
    wait(300);
    capture("n-archivo");
    tap(VK_RIGHT);
    n.when("«Edición»", |v| items(v).first() == Some(&"Deshacer"));
    wait(300);
    capture("n-edicion");
    tap(VK_RIGHT);
    n.when("«Ver»", |v| items(v).first() == Some(&"Ampliar"));
    wait(300);
    capture("n-ver");
    tap(VK_ESCAPE);
    n.when("sin menú", |v| v["menu"].is_null());
    // El puntero que ya estaba donde sale no elige nada hasta que se mueve.
    let picked = |v: &Value| v["menu"].as_array().and_then(|m| m.iter().position(|i| i["picked"] == true));
    let spot = rect(&v["menu"][5]["rect"]).center();
    glide(spot);
    wait(200);
    chord(&[VK_MENU, VK_A]);
    n.when("«Archivo»", |v| v["menu"].is_array());
    wait(300);
    assert_eq!(picked(&n.view()), Some(0));
    glide((spot.0 + 3, spot.1));
    n.when("el de debajo", |v| picked(v) == Some(5));
    tap(VK_ESCAPE);
    n.when("sin menú", |v| v["menu"].is_null());
    // Con el ratón, al pasar por el de al lado se abre ese.
    n.press("Menu(File)");
    n.when("«Archivo»", |v| items(v).first() == Some(&"Nueva pestaña"));
    glide(n.button("Menu(Edit)"));
    n.when("«Edición»", |v| items(v).first() == Some(&"Deshacer"));
    tap(VK_ESCAPE);
    // El de abajo no se sale de la ventana.
    n.press("Menu(Code)");
    let v = n.when("las codificaciones", |v| items(v).contains(&"UTF-16 LE"));
    let last = rect(v["menu"].as_array().unwrap().iter().map(|i| &i["rect"]).rfind(|r| r.is_object()).unwrap());
    assert!(
        last.bottom()
            <= rect(&v["buttons"].as_array().unwrap().iter().find(|b| b["act"] == "Menu(Code)").unwrap()["rect"]).y
    );
    wait(300);
    capture("n-codificacion");
    n.choose("UTF-16 LE");
    n.when("con otra", |v| tab(v)["code"].as_str().unwrap().contains("Utf16Le"));
    // El derecho, en la hoja.
    let (x, y) = spots(n)(1.0, 3.0);
    right_click(x, y);
    n.when("el del botón derecho", |v| items(v).first() == Some(&"Deshacer"));
    capture("n-derecho");
    tap(VK_ESCAPE);

    chord(&[VK_CONTROL, VK_F]);
    n.when("la barra", |v| v["focus"] == 0);
    write("a");
    wait(500);
    capture("n-buscar");
    tap(VK_RETURN);
    n.when("la primera", |v| v["tool"] == "Find");
    chord(&[VK_CONTROL, VK_H]);
    n.when("reemplazar", |v| v["tool"] == "Replace");
    wait(300);
    capture("n-reemplazar");
    tap(VK_ESCAPE);
    n.when("sin barra", |v| v["tool"].is_null());
}

/// Guardar, abrir, y lo que cambie otro programa.
fn guardar(n: &Aparte, dir: &Place) {
    chord(&[VK_CONTROL, VK_S]);
    let h = dialog(n);
    capture("n-guardar");
    // La primera vez, en Documentos y no en la carpeta de trabajo, que es la de Windows.
    println!("para guardar: «{}», en «{}»", win::title(h), folder_of(h));
    assert!(!folder_of(h).contains("Windows"));
    // Mientras tanto la ventana no se puede usar, y si se pide cerrarla se queda.
    assert!(!unsafe { IsWindowEnabled(hwnd(n.hwnd)) }.as_bool());
    close(n.hwnd);
    wait(300);
    answer(n, &dir.at("uno.txt"));
    let v = n.when("guardado", |v| tab(v)["clean"] == true);
    assert_eq!((&v["title"], names(&v)), (&json!("uno.txt - Bloc de notas"), vec!["uno.txt"]));
    let bytes: Vec<u8> = "\u{FEFF}casa una con patio".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(std::fs::read(dir.at("uno.txt")).unwrap(), bytes);

    let two = dir.put("dos.txt", "segundo\nárbol\n".as_bytes());
    chord(&[VK_CONTROL, VK_O]);
    dialog(n);
    capture("n-abrir");
    answer(n, &two);
    let v = n.when("abierto", |v| tab(v)["text"] == "segundo\nárbol\n");
    assert_eq!((names(&v), &tab(&v)["eol"]), (vec!["uno.txt", "dos.txt"], &json!("Lf")));
    // Cancelar no hace nada.
    chord(&[VK_CONTROL, VK_O]);
    dialog(n);
    tap(VK_ESCAPE);
    n.when("contestada", |v| v["errands"] == 0);
    until("otra vez delante", || front() == n.hwnd);

    // Lo cambia otro programa mientras se está en otra ventana.
    let other = open("Otro programa", NORMAL);
    n.when("detrás", |v| v["front"] == false);
    dir.put("dos.txt", b"cambiado por otro");
    close(other);
    until("otra vez delante", || front() == n.hwnd);
    says(n, "cambiado por otro");
    // Y con cambios sin guardar, avisa.
    write("mío ");
    let other = open("Otro programa", NORMAL);
    n.when("detrás", |v| v["front"] == false);
    dir.put("dos.txt", b"otra vez, y mas largo");
    close(other);
    n.when("el aviso", |v| tab(v)["notice"].is_string());
    wait(300);
    capture("n-aviso");
    n.press("Settle(true)");
    says(n, "otra vez, y mas largo");

    chord(&[VK_MENU, VK_V]);
    n.when("«Ver»", |v| v["menu"].is_array());
    n.choose("Fuente");
    dialog(n);
    capture("n-letra");
    tap(VK_ESCAPE);
    n.when("contestada", |v| v["errands"] == 0);
    until("otra vez delante", || front() == n.hwnd);
}

/// Cómo son las hojas, y mandarlas a una impresora que escribe un archivo.
fn imprimir(n: &Aparte, dir: &Place) {
    chord(&[VK_MENU, VK_A]);
    n.when("«Archivo»", |v| v["menu"].is_array());
    n.choose("Configurar página");
    let h = dialog(n);
    capture("n-pagina");
    // El encabezado y el pie son los dos últimos campos.
    let (mut fields, mut last) = (vec![], None);
    while let Ok(h) = unsafe { FindWindowExW(Some(h), last, w!("Edit"), None) } {
        fields.push(h);
        last = Some(h);
    }
    let [.., header, footer] = fields.as_slice() else { panic!("{fields:?}") };
    assert_eq!([text_of(*header), text_of(*footer)], ["&f", "&p"]);
    unsafe { SendMessageW(*header, WM_SETTEXT, None, Some(LPARAM(w!("&lDe prueba&r&f").as_ptr() as isize))) };
    tap(VK_RETURN);
    n.when("contestada", |v| v["errands"] == 0);
    until("otra vez delante", || front() == n.hwnd);
    let v = n.view();
    println!("las hojas: {}", v["paper"]);
    assert_eq!((&v["paper"]["header"], &v["paper"]["footer"]), (&json!("&lDe prueba&r&f"), &json!("&p")));

    chord(&[VK_CONTROL, VK_P]);
    dialog(n);
    capture("n-imprimir");
    tap(VK_ESCAPE);
    n.when("contestada", |v| v["errands"] == 0);
    until("otra vez delante", || front() == n.hwnd);
    // La que trae Windows pregunta dónde deja el archivo.
    let path = dir.at("impreso.pdf");
    chord(&[VK_CONTROL, VK_P]);
    dialog(n);
    tap(VK_RETURN);
    n.when("contestada", |v| v["errands"] == 0);
    until("dónde se deja", || win::title(hwnd(front())).contains("Print Output"));
    wait(500);
    capture("n-impreso");
    write(&path.display().to_string());
    tap(VK_RETURN);
    until_ms(60_000, "impreso", || std::fs::read(&path).is_ok_and(|b| b.trim_ascii_end().ends_with(b"%%EOF")));
    until("otra vez delante", || front() == n.hwnd);
}

/// Abrir el programa otra vez, con un archivo, sin nada y en otra ventana.
fn varias(n: Aparte, dir: &Place) -> Aparte {
    let run = |args: &[&Path]| {
        let start = Instant::now();
        let end = Command::new(exe("tessera-notas.exe")).args(args).status().unwrap();
        println!("se lo pasa a la que hay en {:?}", start.elapsed());
        assert!(end.success());
    };
    let three = dir.put("tres.txt", b"tercero");
    run(&[&three]);
    let v = n.when("el tercero", |v| tab(v)["text"] == "tercero");
    assert_eq!(names(&v), ["uno.txt", "dos.txt", "tres.txt"]);
    // El que ya está abierto no se abre dos veces.
    run(&[&dir.at("uno.txt")]);
    let v = n.when("el primero", |v| v["at"] == 0);
    assert_eq!(v["tabs"].as_array().unwrap().len(), 3);
    run(&[]);
    n.when("una en blanco", |v| v["at"] == 3 && tab(v)["text"] == "");
    write("sin guardar");
    says(&n, "sin guardar");
    // Con el botón del medio, dos seguidas: al cerrarse una, la otra se pone en su sitio.
    for many in [5, 6] {
        chord(&[VK_CONTROL, VK_T]);
        n.when("otra en blanco", |v| names(v).len() == many && v["at"] == many - 1);
    }
    let (x, y) = n.button(&format!("Tab({})", n.view()["tabs"][4]["id"]));
    for _ in 0..2 {
        click_with([MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP], x, y);
    }
    n.when("cerradas", |v| names(v).len() == 4 && v["at"] == 3);

    chord(&[VK_CONTROL, VK_SHIFT, VK_N]);
    let class = |h: &HWND| win::class(*h) == NOTAS && id(*h) != n.hwnd && visible(id(*h));
    let mut two = None;
    until("otra ventana", || {
        two = win::top_level().into_iter().find(class);
        two.is_some_and(|h| front() == id(h))
    });
    let two = id(two.unwrap());
    let v = view_of(two, &dir.0, "notas");
    assert_eq!((names(&v), v["tabs"].as_array().unwrap().len()), (vec![""], 1));
    wait(300);
    capture("n-dos-ventanas");
    chord(&[VK_CONTROL, VK_SHIFT, VK_W]);
    until("cerrada", || !unsafe { IsWindow(Some(hwnd(two))) }.as_bool());
    until("otra vez delante", || front() == n.hwnd);
    n
}

/// Cerrarla, que se caiga, y no querer recordar nada.
fn recordar(mut n: Aparte, dir: &Place) -> Aparte {
    let is_as_was = |v: &Value| {
        names(v) == ["uno.txt", "dos.txt", "tres.txt", "sin guardar"] && v["at"] == 3 && tab(v)["text"] == "sin guardar"
    };
    close(n.hwnd);
    until_ms(3000, "cerrada", || n.child.try_wait().unwrap().is_some());
    drop(n);
    let start = Instant::now();
    n = Aparte::notas(DEFAULT, None);
    println!("abierta con lo de antes en {:?}", start.elapsed());
    n.when("como estaba", is_as_was);
    capture("n-recordado");
    // Lo último se apunta a los dos segundos.
    write("!");
    wait(3500);
    n.child.kill().unwrap();
    n.child.wait().unwrap();
    drop(n);
    n = Aparte::notas(DEFAULT, None);
    n.when("como estaba", |v| v["at"] == 3 && tab(v)["text"] == "sin guardar!");

    // Sin recordar, antes de cerrarla pregunta.
    chord(&[VK_MENU, VK_V]);
    n.when("«Ver»", |v| v["menu"].is_array());
    n.choose("Recordar lo que no se guarde");
    close(n.hwnd);
    n.when("la pregunta", |v| v["question"]["doubt"] == "Unsaved");
    wait(300);
    capture("n-pregunta");
    tap(VK_ESCAPE);
    n.when("sigue abierta", |v| v["question"].is_null() && v["closing"] == false);
    wait(700);
    close(n.hwnd);
    n.when("la pregunta", |v| v["question"]["doubt"] == "Unsaved");
    write("n");
    until_ms(3000, "cerrada", || n.child.try_wait().unwrap().is_some());
    drop(n);
    let left = std::fs::read_dir(dir.at("notas")).unwrap().flatten().map(|f| f.file_name()).collect::<Vec<_>>();
    println!("quedan: {left:?}");

    // Un archivo grande.
    let line = "Una línea cualquiera de un archivo grande, con eñes y números: 0123456789.\r\n";
    let big = dir.put("grande.txt", line.repeat(500_000).as_bytes());
    let start = Instant::now();
    let n = Aparte::notas(DEFAULT, Some(&big));
    n.when("el grande", |v| tab(v)["ready"] == true);
    println!("{} MB en {:?}", line.len() / 2, start.elapsed());
    chord(&[VK_CONTROL, VK_END]);
    n.when("el final", |v| v["picked"][0] == line.len() * 500_000);
    wait(300);
    capture("n-grande");
    n
}
