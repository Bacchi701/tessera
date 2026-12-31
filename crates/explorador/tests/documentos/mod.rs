//! Documentos, sonidos y comprimidos de muestra para las pruebas, escritos a mano.
#![allow(dead_code)]

/// Una página, y algo pintado en ella: una franja azul arriba, de lado a lado, y un trozo rojo abajo a la izquierda.
pub const BOX: &str = "/MediaBox[0 0 300 200]";
pub const DRAWN: &str = "1 0 0 rg 0 0 100 50 re f 0 0 1 rg 0 150 300 50 re f";

/// Un PDF con esas páginas: lo que dice cada una de sí misma, y lo que pinta.
pub fn pdf(pages: &[(&str, &str)]) -> Vec<u8> {
    write(objects(pages), "")
}

/// Un sonido de tantos segundos, sin nada que oír.
pub fn sound(seconds: u32) -> Vec<u8> {
    const RATE: u32 = 8000;
    let long = RATE * seconds;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + long).to_le_bytes());
    out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    // Un byte en cada punto.
    out.extend([RATE, RATE].iter().flat_map(|n| n.to_le_bytes()));
    out.extend(b"\x01\0\x08\0data");
    out.extend(long.to_le_bytes());
    out.resize(out.len() + long as usize, 0x80);
    out
}

/// Un zip con esos archivos, sin encoger ninguno, y con esos nombres tal cual. Los de las carpetas acaban en «/».
pub fn zip(all: &[(&str, &str)]) -> Vec<u8> {
    let (mut out, mut table) = (vec![], vec![]);
    for (name, what) in all {
        let (start, long) = (out.len() as u32, (what.len() as u32).to_le_bytes());
        let mut one = vec![];
        // Con los nombres en UTF-8, y del primer día que se puede poner.
        one.extend(b"\x14\0\0\x08\0\0\0\0\x21\0");
        one.extend(check(what.as_bytes()).to_le_bytes());
        one.extend([long, long].concat());
        one.extend((name.len() as u16).to_le_bytes());
        one.extend([0; 2]);
        for (to, first) in [(&mut out, &b"PK\x03\x04"[..]), (&mut table, b"PK\x01\x02\x14\0")] {
            to.extend(first);
            to.extend(&one);
        }
        out.extend([*name, *what].concat().bytes());
        table.extend([0; 6]);
        table.extend(if name.ends_with('/') { 0x10u32 } else { 0 }.to_le_bytes());
        table.extend(start.to_le_bytes());
        table.extend(name.bytes());
    }
    let (many, long, start) = ((all.len() as u16).to_le_bytes(), table.len() as u32, out.len() as u32);
    out.extend(table);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([many, many].concat());
    out.extend([long, start].iter().flat_map(|n| n.to_le_bytes()));
    out.extend([0; 2]);
    out
}

/// El número con el que se comprueba que algo ha llegado bien.
fn check(all: &[u8]) -> u32 {
    let bit = |n: u32, _| if n & 1 == 1 { n >> 1 ^ 0xedb8_8320 } else { n >> 1 };
    !all.iter().fold(!0, |n, b| (0..8).fold(n ^ u32::from(*b), bit))
}

/// Uno de una página que no se abre sin su contraseña.
pub fn locked() -> Vec<u8> {
    protected(
        "/V 2/R 3/Length 128\
         /O<bc3b611530b0d56d38f4fcc862ce862d43e7afcc8b346c78ed1c40bc023e7473>\
         /U<54ff50b2895b075bbcd221d11b9c53ef28bf4e5e4e758a4164004e56fffa0108>",
    )
}

/// Uno protegido de la manera más nueva.
pub fn sealed() -> Vec<u8> {
    let [short, long] = [32, 48].map(|many| "00".repeat(many));
    protected(&format!(
        "/V 5/R 6/Length 256/CF<</StdCF<</CFM/AESV3/AuthEvent/DocOpen/Length 32>>>>/StmF/StdCF/StrF/StdCF\
         /O<{long}>/U<{long}>/OE<{short}>/UE<{short}>/Perms<{}>",
        "00".repeat(16)
    ))
}

/// Uno pequeñísimo con muchísimas páginas: cada nivel repite unas cuantas veces el que tiene debajo.
pub fn repeated(levels: u32, times: u32) -> Vec<u8> {
    let mut all = vec!["<</Type/Catalog/Pages 2 0 R>>".to_string()];
    for l in 0..levels {
        let up = if l > 0 { format!("/Parent {} 0 R", l + 1) } else { String::new() };
        let kids = format!("{} 0 R ", l + 3).repeat(times as usize);
        all.push(format!("<</Type/Pages{up}/Kids[{kids}]/Count {}>>", times.pow(levels - l)));
    }
    all.push(format!("<</Type/Page/Parent {} 0 R/Resources<<>>{BOX}>>", levels + 1));
    write(all, "")
}

fn protected(how: &str) -> Vec<u8> {
    let mut all = objects(&[(BOX, DRAWN)]);
    all.push(format!("<</Filter/Standard/P -4{how}>>"));
    let id = "<3336306430373465323736303331313630636335616130376465373437626365>";
    let extra = format!("/Encrypt {} 0 R/ID[{id}{id}]", all.len());
    write(all, &extra)
}

fn objects(pages: &[(&str, &str)]) -> Vec<String> {
    let kids: String = (0..pages.len()).map(|i| format!("{} 0 R ", 3 + 2 * i)).collect();
    let mut objects = vec![
        "<</Type/Catalog/Pages 2 0 R>>".to_string(),
        format!("<</Type/Pages/Kids[{kids}]/Count {}>>", pages.len()),
    ];
    for (i, (says, draws)) in pages.iter().enumerate() {
        objects.push(format!("<</Type/Page/Parent 2 0 R/Resources<<>>{says}/Contents {} 0 R>>", 4 + 2 * i));
        objects.push(format!("<</Length {}>>stream\n{draws}\nendstream", draws.len()));
    }
    objects
}

fn write(objects: Vec<String>, extra: &str) -> Vec<u8> {
    let (mut out, mut table) = (b"%PDF-1.4\n".to_vec(), String::from("0000000000 65535 f \n"));
    for (i, o) in objects.iter().enumerate() {
        table += &format!("{:010} 00000 n \n", out.len());
        out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
    }
    let (start, many) = (out.len(), objects.len() + 1);
    let end = format!("trailer\n<</Size {many}/Root 1 0 R{extra}>>\nstartxref\n{start}\n%%EOF\n");
    out.extend(format!("xref\n0 {many}\n{table}{end}").bytes());
    out
}
