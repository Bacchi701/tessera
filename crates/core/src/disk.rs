//! Lo que ocupa un disco: un nodo por carpeta, con la suma de todo lo que lleva dentro. Los
//! archivos no se guardan uno a uno, que serían cientos de megas: se vuelven a leer los de las
//! carpetas que se están mirando.
//!
//! Los nombres van como los da Rust (`OsStr::as_encoded_bytes`): Windows admite algunos que no son
//! texto correcto, y hay que poder volver a abrirlos.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;

/// Una carpeta del árbol.
pub type Id = u32;

/// La que se mira: el disco entero, o la carpeta que se haya pedido.
pub const ROOT: Id = 0;

/// Donde no hay otra. La raíz no cuelga de nadie, así que su número sirve.
const NONE: Id = ROOT;

struct Folder {
    parent: Id,
    /// La primera de las que lleva dentro, y la siguiente de las que van con ella.
    child: Id,
    next: Id,
    /// Dónde empieza su nombre.
    name: u32,
    long: u16,
    /// Contando todo lo que hay dentro, a cualquier profundidad.
    files: u32,
    size: u64,
}

pub struct Tree {
    folders: Vec<Folder>,
    names: Vec<u8>,
}

impl Tree {
    pub fn new(root: &[u8]) -> Self {
        let mut t = Self { folders: vec![], names: vec![] };
        t.push(NONE, root);
        t
    }

    fn push(&mut self, parent: Id, name: &[u8]) {
        let (start, long) = (self.names.len() as u32, name.len() as u16);
        self.names.extend_from_slice(&name[..long as usize]);
        self.folders.push(Folder { parent, child: NONE, next: NONE, name: start, long, files: 0, size: 0 });
    }

    fn at(&self, id: Id) -> &Folder {
        &self.folders[id as usize]
    }

    /// Lo que hay en una carpeta: las que lleva dentro, y cuántos archivos y lo que ocupan. Da el
    /// número de cada una de las nuevas, en el mismo orden.
    pub fn read(&mut self, at: Id, inside: &[impl AsRef<[u8]>], files: u32, size: u64) -> Range<Id> {
        let first = self.folders.len() as Id;
        inside.iter().for_each(|name| self.push(at, name.as_ref()));
        let end = self.folders.len() as Id;
        for id in first..end {
            self.folders[id as usize].next = if id + 1 < end { id + 1 } else { NONE };
        }
        if first < end {
            self.folders[at as usize].child = first;
        }
        self.sum(at, |f| (f.files, f.size) = (f.files + files, f.size + size));
        first..end
    }

    /// Unos archivos de una carpeta ya no están.
    pub fn less(&mut self, at: Id, files: u32, size: u64) {
        self.sum(at, |f| (f.files, f.size) = (f.files.saturating_sub(files), f.size.saturating_sub(size)));
    }

    /// Lo que cambia en una carpeta cambia en todas las que la contienen.
    fn sum(&mut self, mut at: Id, change: impl Fn(&mut Folder)) {
        loop {
            change(&mut self.folders[at as usize]);
            if at == ROOT {
                return;
            }
            at = self.at(at).parent;
        }
    }

    /// Ya no está.
    pub fn cut(&mut self, id: Id) {
        self.forget(id);
        let (parent, next) = (self.at(id).parent, self.at(id).next);
        let before = self.children(parent).find(|c| self.at(*c).next == id);
        match before {
            Some(b) => self.folders[b as usize].next = next,
            None => self.folders[parent as usize].child = next,
        }
    }

    /// Olvida lo que hay en una carpeta, para volver a leerla. Lo que ocupaban sus nodos no se
    /// aprovecha: es poco, y sus números no pueden pasar a ser otros.
    pub fn forget(&mut self, id: Id) {
        let (files, size) = (self.at(id).files, self.at(id).size);
        self.less(id, files, size);
        self.folders[id as usize].child = NONE;
    }

    pub fn name(&self, id: Id) -> &[u8] {
        let f = self.at(id);
        &self.names[f.name as usize..][..f.long as usize]
    }

    pub fn size(&self, id: Id) -> u64 {
        self.at(id).size
    }

    pub fn files(&self, id: Id) -> u32 {
        self.at(id).files
    }

    /// Cuántas carpetas se han encontrado.
    pub fn folders(&self) -> usize {
        self.folders.len()
    }

    pub fn children(&self, id: Id) -> impl Iterator<Item = Id> {
        let some = |id: Id| (id != NONE).then_some(id);
        std::iter::successors(some(self.at(id).child), move |c| some(self.at(*c).next))
    }

    /// De la raíz a ella, las dos incluidas.
    pub fn chain(&self, id: Id) -> Vec<Id> {
        let mut all: Vec<Id> = self.up(id).collect();
        all.reverse();
        all
    }

    /// Es esa carpeta, o está dentro de ella.
    pub fn is_in(&self, id: Id, folder: Id) -> bool {
        self.up(id).any(|i| i == folder)
    }

    fn up(&self, id: Id) -> impl Iterator<Item = Id> {
        std::iter::successors(Some(id), |i| (*i != ROOT).then(|| self.at(*i).parent))
    }

    pub fn path(&self, id: Id) -> Vec<u8> {
        let mut out = vec![];
        for id in self.chain(id) {
            join(&mut out, self.name(id));
        }
        out
    }
}

/// Añade un nombre a una ruta. La de un disco ya acaba en barra.
pub fn join(path: &mut Vec<u8>, name: &[u8]) {
    if path.last().is_some_and(|c| *c != b'\\') {
        path.push(b'\\');
    }
    path.extend_from_slice(name);
}

/// Un archivo de los que más ocupan.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Large {
    pub size: u64,
    /// En qué carpeta está.
    pub at: Id,
    pub name: Box<[u8]>,
}

/// Los que más ocupan de todos los que se van viendo.
pub struct Largest {
    most: usize,
    /// El más pequeño, el primero en salir.
    heap: BinaryHeap<Reverse<Large>>,
}

impl Largest {
    pub fn new(most: usize) -> Self {
        Self { most, heap: BinaryHeap::new() }
    }

    /// Lo que tiene que ocupar otro para entrar. Lo que no ocupa nada no entra.
    pub fn least(&self) -> u64 {
        self.heap.peek().filter(|_| self.heap.len() >= self.most).map_or(1, |l| l.0.size + 1)
    }

    pub fn add(&mut self, size: u64, at: Id, name: &[u8]) {
        if size < self.least() {
            return;
        }
        self.heap.push(Reverse(Large { size, at, name: name.into() }));
        if self.heap.len() > self.most {
            self.heap.pop();
        }
    }

    pub fn keep(&mut self, f: impl Fn(&Large) -> bool) {
        self.heap.retain(|l| f(&l.0));
    }

    /// De más a menos.
    pub fn sorted(&self) -> Vec<&Large> {
        let mut all: Vec<&Large> = self.heap.iter().map(|l| &l.0).collect();
        all.sort_by(|a, b| b.cmp(a));
        all
    }
}

/// Por qué algo no puede ir a la Papelera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    /// Ahí no la hay, o está apagada.
    Bin,
    /// Es más grande que ella: esto es lo que admite.
    Room(u64),
    /// Su ruta es demasiado larga.
    Long,
}

/// Lo que no se ofrece borrar: lo que necesitan Windows y los programas, y las carpetas de cada
/// usuario.
pub struct Guard {
    /// Ni ellas ni nada de lo que llevan dentro.
    closed: Vec<String>,
    /// Ellas no. Lo que llevan dentro, sí.
    kept: Vec<String>,
}

impl Guard {
    /// Lo que pone Windows en la raíz de un disco, también en los que no son el suyo.
    const CLOSED: [&str; 20] = [
        "$recycle.bin",
        "$winreagent",
        "boot",
        "bootmgr",
        "bootnxt",
        "config.msi",
        "documents and settings",
        "dumpstack.log",
        "dumpstack.log.tmp",
        "efi",
        "hiberfil.sys",
        "pagefile.sys",
        "perflogs",
        "program files",
        "program files (x86)",
        "programdata",
        "recovery",
        "swapfile.sys",
        "system volume information",
        "windows",
    ];

    pub fn new(closed: impl IntoIterator<Item = String>, kept: impl IntoIterator<Item = String>) -> Self {
        Self { closed: closed.into_iter().map(plain).collect(), kept: kept.into_iter().map(plain).collect() }
    }

    pub fn allows(&self, path: &str) -> bool {
        let path = plain(path.into());
        // De un disco solo queda la letra.
        let Some((_, rest)) = path.split_once('\\') else { return false };
        let first = rest.split('\\').next().unwrap_or_default();
        let holds = |a: &str, b: &str| b.strip_prefix(a).is_some_and(|r| r.is_empty() || r.starts_with('\\'));
        let needed = Self::CLOSED.contains(&first) || self.closed.iter().any(|c| holds(c, &path) || holds(&path, c));
        !needed && rest != "users" && !self.kept.iter().any(|k| holds(&path, k))
    }
}

/// Windows no distingue mayúsculas en los nombres.
fn plain(path: String) -> String {
    path.trim_end_matches('\\').to_lowercase()
}

/// De qué es un archivo, por cómo acaba su nombre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Video,
    Picture,
    Music,
    Document,
    /// Comprimidos, copias e imágenes de disco.
    Packed,
    Program,
    Other,
}

impl Kind {
    const ENDS: [(Kind, &str); 6] = [
        (Kind::Video, "mp4 mkv avi mov wmv webm m4v mpg mpeg ts m2ts vob flv 3gp ogv"),
        (
            Kind::Picture,
            "jpg jpeg png gif bmp tif tiff webp heic heif avif jxl raw dng cr2 cr3 nef arw orf rw2 raf psd svg",
        ),
        (Kind::Music, "mp3 flac wav m4a aac ogg opus wma aiff ape mid"),
        (Kind::Document, "pdf doc docx xls xlsx ppt pptx odt ods odp txt md rtf csv epub mobi pst ost one html htm"),
        (Kind::Packed, "zip 7z rar gz tar xz bz2 zst cab iso img vhd vhdx vmdk vdi wim esd bak"),
        (Kind::Program, "exe dll sys msi msix appx ocx cpl scr drv pdb lib jar node pyd"),
    ];

    pub fn of(name: &[u8]) -> Kind {
        let end = name.iter().rposition(|c| *c == b'.').filter(|at| *at > 0).map(|at| &name[at + 1..]);
        let is = |end: &[u8], list: &str| list.split(' ').any(|e| e.as_bytes().eq_ignore_ascii_case(end));
        let found = end.and_then(|end| Self::ENDS.iter().find(|(_, list)| is(end, list)));
        found.map_or(Kind::Other, |(kind, _)| *kind)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(t: &Tree, ids: impl Iterator<Item = Id>) -> Vec<String> {
        ids.map(|i| String::from_utf8_lossy(t.name(i)).to_string()).collect()
    }

    #[test]
    fn cada_carpeta_suma_lo_que_lleva_dentro() {
        let mut t = Tree::new(br"C:\");
        let top = t.read(ROOT, &["Users", "Windows"], 2, 100);
        assert_eq!(names(&t, top.clone()), ["Users", "Windows"]);
        let (users, windows) = (top.start, top.start + 1);
        let ana = t.read(users, &["Ana"], 0, 0).start;
        t.read(ana, &[""; 0], 3, 5_000);
        t.read(windows, &[""; 0], 10, 20_000);
        assert_eq!(
            [ROOT, users, ana, windows].map(|i| (t.size(i), t.files(i))),
            [(25_100, 15), (5_000, 3), (5_000, 3), (20_000, 10)]
        );
        assert_eq!(names(&t, t.children(ROOT)), ["Users", "Windows"]);
        assert_eq!(t.children(ana).count(), 0);
        assert_eq!((t.path(ana), t.path(ROOT)), (br"C:\Users\Ana".to_vec(), br"C:\".to_vec()));
        assert_eq!(names(&t, t.chain(ana).into_iter()), [r"C:\", "Users", "Ana"]);
        assert_eq!([ROOT, users, ana, windows].map(|i| t.is_in(ana, i)), [true, true, true, false]);
        assert!(!t.is_in(users, ana));
        assert_eq!(t.folders(), 4);
    }

    #[test]
    fn lo_que_se_quita_deja_de_sumar() {
        let mut t = Tree::new(br"D:\");
        let top = t.read(ROOT, &["a", "b", "c"], 1, 7);
        for (i, id) in top.clone().enumerate() {
            t.read(id, &["dentro"], 1, 10 * (i as u64 + 1));
        }
        let (a, b, c) = (top.start, top.start + 1, top.start + 2);
        // Una de en medio, la primera y la última.
        t.cut(b);
        assert_eq!((names(&t, t.children(ROOT)), t.size(ROOT), t.files(ROOT)), (vec!["a".into(), "c".into()], 47, 3));
        t.cut(a);
        t.cut(c);
        assert_eq!((t.children(ROOT).count(), t.size(ROOT), t.files(ROOT)), (0, 7, 1));
        // Al volver a leer una carpeta se olvida lo que tenía.
        let mut t = Tree::new(br"D:\");
        let a = t.read(ROOT, &["a"], 0, 0).start;
        t.read(a, &["vieja"], 4, 400);
        t.forget(a);
        assert_eq!((t.size(ROOT), t.files(ROOT), t.children(a).count()), (0, 0, 0));
        t.read(a, &["nueva"], 1, 50);
        assert_eq!((t.size(ROOT), names(&t, t.children(a))), (50, vec!["nueva".into()]));
    }

    #[test]
    fn un_archivo_menos_se_descuenta_de_las_que_lo_contienen() {
        let mut t = Tree::new(br"D:\");
        let a = t.read(ROOT, &["a"], 0, 0).start;
        let b = t.read(a, &["b"], 2, 500).start;
        t.read(b, &[""; 0], 1, 40);
        t.less(a, 1, 300);
        assert_eq!([ROOT, a, b].map(|i| (t.files(i), t.size(i))), [(2, 240), (2, 240), (1, 40)]);
        // Ha crecido desde que se leyó: no puede quedar debiendo, ni al quitar después lo demás.
        t.less(b, 1, 10_000);
        assert_eq!([ROOT, a, b].map(|i| (t.files(i), t.size(i))), [(1, 0), (1, 0), (0, 0)]);
        t.read(b, &[""; 0], 1, 70);
        t.cut(b);
        assert_eq!((t.size(ROOT), t.children(a).count()), (0, 0));
    }

    #[test]
    fn lo_que_windows_necesita_no_se_ofrece_borrarlo() {
        let own = |p: &str| p.replace('~', r"C:\Users\Ana");
        let g = Guard::new(
            [r"C:\Windows", r"E:\Programas raros", r"~\AppData\Local\Packages"].map(own),
            ["~", r"~\Documents", r"D:\Fotos\Mías", r"~\AppData\Local"].map(own),
        );
        for no in [
            // Los discos.
            r"C:\",
            r"D:\",
            // Lo cerrado, lo que lleva dentro y las que lo contienen.
            r"C:\Windows",
            r"c:\windows\TEMP",
            r"E:\Programas raros\Juego\datos.pak",
            r"~\appdata\local\packages\Una",
            // Las del usuario, y las que las contienen.
            r"C:\Users",
            "~",
            r"~\Documents",
            r"D:\Fotos",
            r"D:\fotos\mías",
            r"~\AppData",
            // En la raíz de cualquier disco, lo que pone Windows.
            r"C:\pagefile.sys",
            r"D:\$Recycle.Bin\S-1-5",
            r"D:\System Volume Information",
            r"F:\Windows\System32",
            r"F:\Program Files (x86)\Algo",
            r"C:\ProgramData\Algo",
        ] {
            assert!(!g.allows(&own(no)), "{no}");
        }
        for yes in [
            r"~\Documents\tesis.docx",
            r"~\Downloads\juego.iso",
            r"~\AppData\Local\Temp\x",
            r"D:\Fotos\Mías\2019",
            r"D:\Fotos\otras",
            r"D:\Juegos\Windows",
            r"C:\Windows.old",
            r"C:\Users\Ana María",
        ] {
            assert!(g.allows(&own(yes)), "{yes}");
        }
    }

    #[test]
    fn un_nodo_ocupa_poco() {
        // En un disco lleno hay cientos de miles.
        assert!(size_of::<Folder>() <= 32, "{}", size_of::<Folder>());
    }

    #[test]
    fn se_queda_con_los_mas_grandes() {
        let mut l = Largest::new(3);
        l.add(0, 4, b"nada");
        assert_eq!((l.least(), l.sorted().len()), (1, 0));
        for (size, name) in [(5, "e"), (9, "a"), (1, "z"), (7, "c"), (8, "b"), (2, "y")] {
            l.add(size, 4, name.as_bytes());
        }
        let all: Vec<_> = l.sorted().iter().map(|f| (f.size, String::from_utf8_lossy(&f.name).to_string())).collect();
        assert_eq!(all, [(9, "a".into()), (8, "b".into()), (7, "c".into())]);
        assert_eq!(l.least(), 8);
        // Los de una carpeta que ya no está.
        l.keep(|f| f.size != 8);
        assert_eq!((l.least(), l.sorted().len()), (1, 2));
    }

    #[test]
    fn el_tipo_sale_del_nombre() {
        for (name, kind) in [
            ("película.MKV", Kind::Video),
            ("IMG_2041.HEIC", Kind::Picture),
            ("tema.flac", Kind::Music),
            ("tesis.docx", Kind::Document),
            ("copia.7z", Kind::Packed),
            ("disco.vhdx", Kind::Packed),
            ("juego.exe", Kind::Program),
            ("d3d12.dll", Kind::Program),
            ("sin extension", Kind::Other),
            (".mp4", Kind::Other),
            ("raro.", Kind::Other),
            ("datos.pak", Kind::Other),
        ] {
            assert_eq!(Kind::of(name.as_bytes()), kind, "{name}");
        }
    }
}
