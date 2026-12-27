//! Fotos de muestra para las pruebas, escritas a mano: así cada una lleva justo lo que se quiere
//! comprobar. Los colores van en RGB.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use tessera_app::board::Picture;
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::{GUID, HSTRING};

pub const RED: [u8; 3] = [220, 30, 30];
pub const GREEN: [u8; 3] = [30, 200, 40];
pub const BLUE: [u8; 3] = [30, 60, 230];
pub const SAND: [u8; 3] = [240, 230, 120];

pub const COLORS: [[u8; 3]; 4] = [RED, GREEN, BLUE, SAND];

/// Una carpeta que se borra al terminar.
pub struct Place(pub PathBuf);

impl Place {
    /// De paso, pone COM en el hilo.
    pub fn new(name: &str) -> Place {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let dir = std::env::temp_dir().join(format!("tessera-fotos-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Place(dir)
    }
    pub fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    pub fn put(&self, name: &str, data: &[u8]) -> PathBuf {
        std::fs::write(self.at(name), data).unwrap();
        self.at(name)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn at(p: &mut Picture, x: i32, y: i32) -> [u8; 4] {
    let i = y as usize * p.stride() + x as usize * 4;
    p.pixels()[i..i + 4].try_into().unwrap()
}

pub fn near(a: [u8; 4], rgb: [u8; 3], by: u8) -> bool {
    a[3] == 255 && [a[2], a[1], a[0]].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= by)
}

/// Los cuatro cuadrantes están en su sitio.
pub fn check(p: &mut Picture, colors: [[u8; 3]; 4], by: u8, what: &str) {
    let (w, h) = p.size;
    let spots = [(w / 4, h / 4), (3 * w / 4, h / 4), (w / 4, 3 * h / 4), (3 * w / 4, 3 * h / 4)];
    for ((x, y), rgb) in spots.into_iter().zip(colors) {
        let seen = at(p, x, y);
        assert!(near(seen, rgb, by), "{what}, en {x},{y}: {seen:?} y no {rgb:?}");
    }
}

/// Cuatro cuadrantes: rojo y verde arriba, azul y arena abajo.
pub fn quarter(x: usize, y: usize, w: usize, h: usize) -> [u8; 3] {
    match (x < w / 2, y < h / 2) {
        (true, true) => RED,
        (false, true) => GREEN,
        (true, false) => BLUE,
        (false, false) => SAND,
    }
}

/// Todos los puntos seguidos, cada uno con los bytes que dé `f`.
pub fn points(w: usize, h: usize, f: impl Fn(usize, usize) -> Vec<u8>) -> Vec<u8> {
    (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect()
}

pub fn quarters(w: usize, h: usize) -> Vec<u8> {
    points(w, h, |x, y| quarter(x, y, w, h).to_vec())
}

pub fn crc(data: &[u8]) -> u32 {
    !data
        .iter()
        .fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }))
}

/// Un PNG sin comprimir: `kind` es el tipo de color de la norma (2 RGB, 3 paleta, 6 RGBA) y
/// `extra` los trozos que van antes de los puntos.
pub fn png(w: usize, h: usize, depth: u8, kind: u8, points: &[u8], extra: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let row = points.len() / h;
    let raw: Vec<u8> = points.chunks(row).flat_map(|r| [&[0], r].concat()).collect();
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), v| ((a + *v as u32) % 65521, (b + a + *v as u32) % 65521));
    let mut z = vec![0x78, 0x01];
    let blocks = raw.chunks(65535);
    let last = blocks.len() - 1;
    for (i, block) in blocks.enumerate() {
        z.push((i == last) as u8);
        z.extend((block.len() as u16).to_le_bytes());
        z.extend((!(block.len() as u16)).to_le_bytes());
        z.extend(block);
    }
    z.extend((b << 16 | a).to_be_bytes());
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        out.extend((data.len() as u32).to_be_bytes());
        let body = [name, data].concat();
        out.extend(&body);
        out.extend(crc(&body).to_be_bytes());
    };
    let size = [(w as u32).to_be_bytes(), (h as u32).to_be_bytes()].concat();
    chunk(b"IHDR", &[&size[..], &[depth, kind, 0, 0, 0]].concat());
    extra.iter().for_each(|(name, data)| chunk(name, data));
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

/// Lo escribe el códec de Windows. Hace falta COM en el hilo.
pub fn encode(path: &Path, kind: &GUID, format: &GUID, (w, h): (usize, usize), points: &[u8]) {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
        let out = wic.CreateStream().unwrap();
        out.InitializeFromFilename(&HSTRING::from(path), GENERIC_WRITE.0).unwrap();
        let file = wic.CreateEncoder(kind, std::ptr::null()).unwrap();
        file.Initialize(&out, WICBitmapEncoderNoCache).unwrap();
        let mut frame = None;
        file.CreateNewFrame(&mut frame, std::ptr::null_mut()).unwrap();
        let frame = frame.unwrap();
        frame.Initialize(None).unwrap();
        frame.SetSize(w as u32, h as u32).unwrap();
        let mut got = *format;
        frame.SetPixelFormat(&mut got).unwrap();
        assert_eq!(got, *format, "el códec no escribe ese formato");
        frame.WritePixels(h as u32, (points.len() / h) as u32, points).unwrap();
        frame.Commit().unwrap();
        file.Commit().unwrap();
    }
}

pub fn jpeg(path: &Path, size: (usize, usize), rgb: &[u8]) -> Vec<u8> {
    let bgr: Vec<u8> = rgb.as_chunks::<3>().0.iter().flat_map(|[r, g, b]| [*b, *g, *r]).collect();
    encode(path, &GUID_ContainerFormatJpeg, &GUID_WICPixelFormat24bppBGR, size, &bgr);
    std::fs::read(path).unwrap()
}

/// Mete un trozo al principio de un JPEG.
fn with_segment(jpeg: &[u8], marker: u8, data: &[u8]) -> Vec<u8> {
    let long = (data.len() as u16 + 2).to_be_bytes();
    [&jpeg[..2], &[0xFF, marker], &long, data, &jpeg[2..]].concat()
}

/// Como lo apunta una cámara que se sostuvo girada.
pub fn with_orientation(jpeg: &[u8], n: u16) -> Vec<u8> {
    let mut exif = b"Exif\0\0MM\0\x2A\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
    exif.extend(n.to_be_bytes());
    exif.extend([0; 6]);
    with_segment(jpeg, 0xE1, &exif)
}

pub fn with_profile(jpeg: &[u8], profile: &[u8]) -> Vec<u8> {
    with_segment(jpeg, 0xE2, &[b"ICC_PROFILE\0\x01\x01", profile].concat())
}

/// Un perfil igual que el corriente, pero con el rojo y el verde cambiados.
pub fn swapped_profile() -> Vec<u8> {
    let fixed = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
    let xyz = |v: [f64; 3]| [b"XYZ \0\0\0\0".to_vec(), v.into_iter().flat_map(fixed).collect()].concat();
    let name = b"Rojo por verde\0";
    let mut desc = [b"desc\0\0\0\0", &(name.len() as u32).to_be_bytes()[..], name].concat();
    desc.extend([0; 78]);
    // Gamma 2,2.
    let curve = b"curv\0\0\0\0\0\0\0\x01\x02\x33\0\0".to_vec();
    let tags: [(&[u8; 4], Vec<u8>); 9] = [
        (b"desc", desc),
        (b"cprt", b"text\0\0\0\0libre\0".to_vec()),
        (b"wtpt", xyz([0.9642, 1.0, 0.8249])),
        (b"rXYZ", xyz([0.3851, 0.7169, 0.0971])),
        (b"gXYZ", xyz([0.4360, 0.2225, 0.0139])),
        (b"bXYZ", xyz([0.1431, 0.0606, 0.7141])),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ];
    let (mut index, mut data) = ((tags.len() as u32).to_be_bytes().to_vec(), vec![]);
    for (name, body) in tags {
        index.extend(*name);
        index.extend((132 + 12 * 9 + data.len() as u32).to_be_bytes());
        index.extend((body.len() as u32).to_be_bytes());
        data.extend(&body);
        // Cada uno empieza en un múltiplo de cuatro.
        data.resize(data.len().next_multiple_of(4), 0);
    }
    let mut head = vec![0u8; 128];
    let mut put = |at: usize, v: &[u8]| head[at..at + v.len()].copy_from_slice(v);
    put(0, &((128 + index.len() + data.len()) as u32).to_be_bytes());
    put(8, &[2, 0x10, 0, 0]);
    put(12, b"mntrRGB XYZ ");
    put(24, &[7, 0xEA, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
    put(36, b"acspMSFT");
    put(68, &[0.9642, 1.0, 0.8249].into_iter().flat_map(fixed).collect::<Vec<_>>());
    [head, index, data].concat()
}

/// Un TIFF sin comprimir, con su orientación.
pub fn tiff(w: usize, h: usize, rgb: &[u8], orientation: u16) -> Vec<u8> {
    let mut out = b"II\x2A\0\x08\0\0\0".to_vec();
    let entries: [(u16, u16, u32, u32); 10] = [
        (256, 4, 1, w as u32),
        (257, 4, 1, h as u32),
        // Tres muestras de ocho bits: no caben aquí y van después de la tabla.
        (258, 3, 3, 8 + 2 + 12 * 10 + 4),
        (259, 3, 1, 1),
        (262, 3, 1, 2),
        (273, 4, 1, 8 + 2 + 12 * 10 + 4 + 6),
        (274, 3, 1, orientation as u32),
        (277, 3, 1, 3),
        (278, 4, 1, h as u32),
        (279, 4, 1, rgb.len() as u32),
    ];
    out.extend((entries.len() as u16).to_le_bytes());
    for (tag, kind, n, value) in entries {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(n.to_le_bytes());
        out.extend(value.to_le_bytes());
    }
    out.extend([0; 4]);
    out.extend([8, 0, 8, 0, 8, 0]);
    out.extend(rgb);
    out
}

/// Un cuadro de un GIF: dónde va, centésimas que dura, qué deja al irse y, de cada punto, cuál de
/// los cuatro colores. El 0 no tapa lo de debajo.
pub struct Cell {
    pub at: (u16, u16, u16, u16),
    pub hundredths: u16,
    pub leaves: u8,
    pub points: Vec<u8>,
}

/// De un color, salvo su primer punto, que no tapa.
pub fn gif_cell(at: (u16, u16, u16, u16), hundredths: u16, leaves: u8, color: u8) -> Cell {
    let mut points = vec![color; at.2 as usize * at.3 as usize];
    points[0] = 0;
    Cell { at, hundredths, leaves, points }
}

/// La paleta es: nada, rojo, verde y azul.
pub fn gif(size: (u16, u16), cells: &[Cell]) -> Vec<u8> {
    let mut out = b"GIF89a".to_vec();
    out.extend([size.0.to_le_bytes(), size.1.to_le_bytes()].concat());
    out.extend([0b1000_0001, 0, 0]);
    [[0; 3], RED, GREEN, BLUE].iter().for_each(|c| out.extend(c));
    out.extend(b"\x21\xFF\x0BNETSCAPE2.0\x03\x01\0\0\0");
    for c in cells {
        out.extend([0x21, 0xF9, 4, c.leaves << 2 | 1]);
        out.extend(c.hundredths.to_le_bytes());
        out.extend([0, 0, 0x2C]);
        let (x, y, w, h) = c.at;
        [x, y, w, h].iter().for_each(|v| out.extend(v.to_le_bytes()));
        out.extend([0, 2]);
        // Un aviso de «empezar de cero» antes de cada punto: así todos los códigos son de tres
        // bits y no hay nada que comprimir.
        let codes = c.points.iter().flat_map(|p| [4u8, *p]).chain([4, 5]);
        let (mut data, mut held, mut bits) = (vec![], 0u32, 0);
        for code in codes {
            held |= (code as u32) << bits;
            bits += 3;
            while bits >= 8 {
                data.push(held as u8);
                (held, bits) = (held >> 8, bits - 8);
            }
        }
        data.push(held as u8);
        for block in data.chunks(255) {
            out.push(block.len() as u8);
            out.extend(block);
        }
        out.push(0);
    }
    out.push(0x3B);
    out
}

/// Un icono con varios tamaños, cada uno guardado como PNG.
pub fn icon(images: &[(u8, Vec<u8>)]) -> Vec<u8> {
    let mut out = [&[0, 0, 1, 0], &(images.len() as u16).to_le_bytes()[..]].concat();
    let mut at = 6 + 16 * images.len() as u32;
    for (side, png) in images {
        out.extend([*side, *side, 0, 0, 1, 0, 32, 0]);
        out.extend((png.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        at += png.len() as u32;
    }
    images.iter().for_each(|(_, png)| out.extend(png));
    out
}
