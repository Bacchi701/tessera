//! Lee fotos con los códecs de Windows: los que trae y los que se instalen de su tienda.

use std::fs::File;
use std::io::{ErrorKind, Read};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use tessera_app::board::Picture;
use tessera_core::geom::Rect;
use tessera_core::photo::{Leaves, Pose, Want, is_srgb, lasts};
use tessera_core::photo_view::Trouble;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::MF_E_TOPO_CODEC_NOT_FOUND;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::*;
use windows::core::{Error, GUID, Interface, PCWSTR, Result as Windows, w};

/// Un archivo de hasta esto se lee entero y se cierra enseguida: así se puede borrar, mover o
/// volver a guardar mientras se ve.
const WHOLE: u64 = 64 << 20;
/// Los puntos que se admiten en una foto y en un GIF, que se arma entero en la memoria.
const MOST: i64 = 250_000_000;
const MOST_MOVING: i64 = 16_000_000;

/// Los formatos con los que se trabaja tal cual. Los demás se pasan antes a
/// [`GUID_WICPixelFormat32bppPBGRA`].
const PLAIN: [GUID; 4] = [
    GUID_WICPixelFormat24bppBGR,
    GUID_WICPixelFormat32bppBGR,
    GUID_WICPixelFormat8bppGray,
    GUID_WICPixelFormat32bppCMYK,
];

/// Lo que Windows trae para leer imágenes.
pub struct Codecs {
    wic: IWICImagingFactory,
}

/// Una foto abierta. Los puntos no se leen hasta que se piden.
pub struct Source {
    /// Lo que mide, tal como está guardada.
    pub raw: (i32, i32),
    pub pose: Pose,
    /// Los cuadros que tiene, si se mueve.
    pub cells: u32,
    wic: IWICImagingFactory,
    /// De donde salen los puntos: el archivo o, ya descodificada, la memoria.
    image: IWICBitmapSource,
    /// Lo que mide `image`, que puede ser menos que la foto.
    size: (i32, i32),
    profile: Option<IWICColorContext>,
    decoder: Option<IWICBitmapDecoder>,
    /// El archivo. Va el último, porque lo de arriba lee de él hasta que se suelta.
    _file: Held,
}

enum Held {
    Bytes { _all: Vec<u8> },
    Open { _file: File },
    Nothing,
}

/// Un cuadro de un GIF.
pub struct Cell {
    pub at: Rect,
    pub bgra: Vec<u8>,
    pub leaves: Leaves,
    /// Milésimas.
    pub lasts: u32,
}

impl Codecs {
    /// Hace falta COM en el hilo.
    pub fn new() -> Windows<Self> {
        Ok(Self { wic: unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? } })
    }

    /// Las de los archivos que se saben leer, sin punto y en minúsculas.
    pub fn extensions(&self) -> Vec<String> {
        let mut out = vec![];
        let (which, how) = (WICDecoder.0 as u32, WICComponentEnumerateDefault.0 as u32);
        let Ok(all) = (unsafe { self.wic.CreateComponentEnumerator(which, how) }) else { return out };
        let mut one = [None];
        while unsafe { all.Next(&mut one, None) } == S_OK {
            let Some(codec) = one[0].take().and_then(|c| c.cast::<IWICBitmapCodecInfo>().ok()) else { continue };
            let (mut text, mut n) = ([0u16; 512], 0);
            if unsafe { codec.GetFileExtensions(&mut text, &mut n) }.is_ok() {
                let text = String::from_utf16_lossy(&text[..(n as usize).min(text.len())]).to_lowercase();
                let each = text.split([',', ';', '\0']).map(|e| e.trim().trim_start_matches('.'));
                out.extend(each.filter(|e| !e.is_empty() && !e.contains(['.', '*'])).map(String::from));
            }
        }
        out.sort();
        out.dedup();
        out
    }

    pub fn open(&self, path: &Path) -> Result<Source, Trouble> {
        let mut file = File::open(path).map_err(|e| unread(&e))?;
        let long = file.metadata().map_err(|e| unread(&e))?.len();
        if long > WHOLE {
            let h = file.as_raw_handle() as usize;
            let way = WICDecodeMetadataCacheOnDemand;
            let decoder = unsafe { self.wic.CreateDecoderFromFileHandle(h, std::ptr::null(), way) };
            return self.source(decoder, Held::Open { _file: file }).map_err(|e| self.why(&e, path));
        }
        let mut all = Vec::with_capacity(long as usize);
        file.read_to_end(&mut all).map_err(|e| unread(&e))?;
        let decoder = unsafe {
            self.wic.CreateStream().and_then(|s| {
                s.InitializeFromMemory(&all)?;
                self.wic.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            })
        };
        self.source(decoder, Held::Bytes { _all: all }).map_err(|e| self.why(&e, path))
    }

    fn source(&self, decoder: Windows<IWICBitmapDecoder>, file: Held) -> Windows<Source> {
        // En este orden para que, si algo falla, el archivo se suelte después que quien lo lee.
        let file = file;
        let decoder = decoder?;
        unsafe {
            let kind = decoder.GetContainerFormat()?;
            let count = decoder.GetFrameCount()?;
            let mut frame = decoder.GetFrame(0)?;
            let mut raw = size(&frame)?;
            if kind == GUID_ContainerFormatIco {
                for i in 1..count {
                    let Ok(other) = decoder.GetFrame(i) else { continue };
                    let long = size(&other)?;
                    if long > raw {
                        (frame, raw) = (other, long);
                    }
                }
            }
            let mut cells = 1;
            if kind == GUID_ContainerFormatGif && count > 1 {
                let all = canvas(&decoder).unwrap_or(raw);
                if area(all) <= MOST_MOVING {
                    (cells, raw) = (count, all);
                }
            }
            if area(raw) > MOST {
                return Err(WINCODEC_ERR_IMAGESIZEOUTOFRANGE.into());
            }
            let (pose, profile) = (orientation(&frame), self.profile(&frame));
            let (wic, image) = (self.wic.clone(), frame.cast()?);
            Ok(Source { raw, pose, cells, wic, image, size: raw, profile, decoder: Some(decoder), _file: file })
        }
    }

    /// Nada si es el corriente o no trae ninguno.
    fn profile(&self, frame: &IWICBitmapFrameDecode) -> Option<IWICColorContext> {
        unsafe {
            let mut n = 0;
            frame.GetColorContexts(&mut [], &mut n).ok()?;
            let mut all: Vec<_> = (0..n.min(8)).map(|_| self.wic.CreateColorContext().ok()).collect();
            frame.GetColorContexts(&mut all, &mut n).ok()?;
            all.into_iter().flatten().find(|c| {
                if c.GetType() == Ok(WICColorContextExifColorSpace) {
                    // El 2 es Adobe RGB. El otro que se usa, el 1, es el corriente.
                    return c.GetExifColorSpace() == Ok(2);
                }
                let mut long = 0;
                let _ = c.GetProfileBytes(&mut [], &mut long);
                let mut bytes = vec![0; long as usize];
                long > 0 && c.GetProfileBytes(&mut bytes, &mut long).is_ok() && !is_srgb(&bytes)
            })
        }
    }

    fn why(&self, e: &Error, path: &Path) -> Trouble {
        match e.code() {
            E_OUTOFMEMORY | WINCODEC_ERR_IMAGESIZEOUTOFRANGE => Trouble::Huge,
            // El de su envoltorio está, pero falta el de dentro: pasa con las fotos de los iPhone.
            MF_E_TOPO_CODEC_NOT_FOUND => Trouble::Unknown,
            WINCODEC_ERR_COMPONENTNOTFOUND | WINCODEC_ERR_UNKNOWNIMAGEFORMAT | REGDB_E_CLASSNOTREG => {
                let name = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if self.extensions().contains(&name) { Trouble::Broken } else { Trouble::Unknown }
            }
            _ => Trouble::Broken,
        }
    }
}

fn unread(e: &std::io::Error) -> Trouble {
    const GONE: [WIN32_ERROR; 5] =
        [ERROR_BAD_NETPATH, ERROR_BAD_NET_NAME, ERROR_INVALID_NAME, ERROR_NOT_READY, ERROR_INVALID_DRIVE];
    let code = WIN32_ERROR(e.raw_os_error().unwrap_or(0) as u32);
    match e.kind() {
        ErrorKind::OutOfMemory => Trouble::Huge,
        ErrorKind::NotFound => Trouble::Gone,
        _ if GONE.contains(&code) => Trouble::Gone,
        _ => Trouble::Denied,
    }
}

fn size(image: &IWICBitmapSource) -> Windows<(i32, i32)> {
    let (mut w, mut h) = (0, 0);
    unsafe { image.GetSize(&mut w, &mut h)? };
    match (i32::try_from(w), i32::try_from(h)) {
        (Ok(w @ 1..), Ok(h @ 1..)) => Ok((w, h)),
        _ => Err(WINCODEC_ERR_IMAGESIZEOUTOFRANGE.into()),
    }
}

fn area(size: (i32, i32)) -> i64 {
    size.0 as i64 * size.1 as i64
}

fn number(from: &IWICMetadataQueryReader, name: PCWSTR) -> Option<u16> {
    let mut v = PROPVARIANT::default();
    unsafe { from.GetMetadataByName(name, &mut v) }.ok()?;
    u16::try_from(&v).ok()
}

fn canvas(decoder: &IWICBitmapDecoder) -> Option<(i32, i32)> {
    let meta = unsafe { decoder.GetMetadataQueryReader() }.ok()?;
    let long = |name| number(&meta, name).filter(|n| *n > 0).map(i32::from);
    Some((long(w!("/logscrdesc/Width"))?, long(w!("/logscrdesc/Height"))?))
}

/// La que apuntó la cámara.
fn orientation(frame: &IWICBitmapFrameDecode) -> Pose {
    // La primera es la que Windows busca donde toque según el tipo. Las demás, por si no la busca.
    let ways = [
        w!("System.Photo.Orientation"),
        w!("/app1/ifd/{ushort=274}"),
        w!("/ifd/{ushort=274}"),
        w!("/xmp/tiff:Orientation"),
        w!("/ifd/xmp/tiff:Orientation"),
        w!("/heifProps/Orientation"),
    ];
    let meta = unsafe { frame.GetMetadataQueryReader() }.ok();
    let n = meta.and_then(|m| ways.into_iter().filter_map(|way| number(&m, way)).find(|n| (1..=8).contains(n)));
    Pose::from_exif(n.unwrap_or(1))
}

impl Source {
    pub fn read(&self, want: Want) -> Result<Picture, Trouble> {
        self.pixels(want).map_err(|e| failed(&e))
    }

    fn pixels(&self, want: Want) -> Windows<Picture> {
        let mut image = self.image.clone();
        unsafe {
            if !PLAIN.contains(&image.GetPixelFormat()?) {
                image = self.convert(&image)?;
            }
            if want.level != self.size {
                image = self.shrink(&image, want.level)?;
            }
            let part = want.part;
            if (part.x, part.y, part.w, part.h) != (0, 0, want.level.0, want.level.1) {
                let clip = self.wic.CreateBitmapClipper()?;
                clip.Initialize(&image, &WICRect { X: part.x, Y: part.y, Width: part.w, Height: part.h })?;
                image = clip.cast()?;
            }
            // Los colores al final: así solo se pasan los puntos que se van a ver.
            if let Some(profile) = &self.profile {
                image = self.colored(&image, profile).unwrap_or(image);
            }
            let image = self.convert(&image)?;
            let mut out = Picture::new(part.w, part.h)?;
            let row = out.stride() as u32;
            image.CopyPixels(std::ptr::null(), row, out.pixels())?;
            Ok(out)
        }
    }

    fn shrink(&self, image: &IWICBitmapSource, to: (i32, i32)) -> Windows<IWICBitmapSource> {
        // Pegado a un JPEG del archivo, le pide directamente la mitad, el cuarto o el octavo.
        let sized = unsafe { self.wic.CreateBitmapScaler()? };
        let way = WICBitmapInterpolationModeHighQualityCubic;
        unsafe { sized.Initialize(image, to.0 as u32, to.1 as u32, way)? };
        sized.cast()
    }

    fn convert(&self, image: &IWICBitmapSource) -> Windows<IWICBitmapSource> {
        const TO: GUID = GUID_WICPixelFormat32bppPBGRA;
        unsafe {
            if image.GetPixelFormat()? == TO {
                return Ok(image.clone());
            }
            let out = self.wic.CreateFormatConverter()?;
            out.Initialize(image, &TO, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
            out.cast()
        }
    }

    fn colored(&self, image: &IWICBitmapSource, profile: &IWICColorContext) -> Windows<IWICBitmapSource> {
        unsafe {
            let usual = self.wic.CreateColorContext()?;
            usual.InitializeFromExifColorSpace(1)?;
            let sheer = image.GetPixelFormat()? == GUID_WICPixelFormat32bppPBGRA;
            let to = if sheer { GUID_WICPixelFormat32bppPBGRA } else { GUID_WICPixelFormat24bppBGR };
            let out = self.wic.CreateColorTransformer()?;
            out.Initialize(image, profile, &usual, &to)?;
            out.cast()
        }
    }

    /// Se queda con la foto ya descodificada, con ese detalle o más, y suelta el archivo.
    pub fn hold(&mut self, level: (i32, i32)) -> Result<(), Trouble> {
        self.keep(level).map_err(|e| failed(&e))
    }

    fn keep(&mut self, level: (i32, i32)) -> Windows<()> {
        let mut image = self.image.clone();
        unsafe {
            let mut size = self.size;
            if let Some(less) = native(&image, level) {
                (image, size) = (self.shrink(&image, less)?, less);
            }
            if !PLAIN.contains(&image.GetPixelFormat()?) {
                image = self.convert(&image)?;
            }
            let kept = self.wic.CreateBitmapFromSource(&image, WICBitmapCacheOnLoad)?;
            drop(image);
            (self.image, self.size) = (kept.cast()?, size);
        }
        self.decoder = None;
        self._file = Held::Nothing;
        Ok(())
    }

    pub fn cell(&self, i: u32) -> Result<Cell, Trouble> {
        self.frame(i).map_err(|e| failed(&e))
    }

    fn frame(&self, i: u32) -> Windows<Cell> {
        let Some(decoder) = &self.decoder else { return Err(WINCODEC_ERR_FRAMEMISSING.into()) };
        unsafe {
            let frame = decoder.GetFrame(i)?;
            let (w, h) = size(&frame)?;
            let meta = frame.GetMetadataQueryReader().ok();
            let number = |name| meta.as_ref().and_then(|m| number(m, name)).unwrap_or(0);
            let (x, y) = (number(w!("/imgdesc/Left")), number(w!("/imgdesc/Top")));
            let mut bgra = vec![0; w as usize * h as usize * 4];
            self.convert(&frame.cast()?)?.CopyPixels(std::ptr::null(), w as u32 * 4, &mut bgra)?;
            Ok(Cell {
                at: Rect::new(x as i32, y as i32, w, h),
                bgra,
                leaves: Leaves::from_gif(number(w!("/grctlext/Disposal")) as u8),
                lasts: lasts(number(w!("/grctlext/Delay"))),
            })
        }
    }
}

/// El tamaño más pequeño que el códec sabe dar por su cuenta sin bajar de `level`, si no es el
/// de la foto entera.
fn native(image: &IWICBitmapSource, level: (i32, i32)) -> Option<(i32, i32)> {
    let raw = size(image).ok()?;
    let codec: IWICBitmapSourceTransform = image.cast().ok()?;
    [8, 4, 2].into_iter().find_map(|k| {
        let less = |n: i32| (n + k - 1) / k;
        let (w, h) = (less(raw.0), less(raw.1));
        let (mut a, mut b) = (w as u32, h as u32);
        unsafe { codec.GetClosestSize(&mut a, &mut b) }.ok()?;
        (w >= level.0 && h >= level.1 && (a, b) == (w as u32, h as u32)).then_some((w, h))
    })
}

fn failed(e: &Error) -> Trouble {
    match e.code() {
        E_OUTOFMEMORY => Trouble::Huge,
        MF_E_TOPO_CODEC_NOT_FOUND => Trouble::Unknown,
        _ => Trouble::Broken,
    }
}

/// Deja ver lo que haya detrás en algún punto.
pub fn sheer(p: &mut Picture) -> bool {
    p.pixels().as_chunks::<4>().0.iter().any(|p| p[3] != 255)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::muestras::*;
    use std::path::PathBuf;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

    /// Una carpeta que se borra al terminar.
    struct Place(PathBuf);
    impl Place {
        fn new(name: &str) -> Place {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let dir = std::env::temp_dir().join(format!("tessera-fotos-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            Place(dir)
        }
        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
        fn put(&self, name: &str, data: &[u8]) -> PathBuf {
            std::fs::write(self.at(name), data).unwrap();
            self.at(name)
        }
    }
    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn open(path: &Path) -> Source {
        Codecs::new().unwrap().open(path).unwrap_or_else(|t| panic!("{}: {t:?}", path.display()))
    }
    fn whole(level: (i32, i32)) -> Want {
        Want { level, part: Rect::new(0, 0, level.0, level.1) }
    }
    fn at(p: &mut Picture, x: i32, y: i32) -> [u8; 4] {
        let i = y as usize * p.stride() + x as usize * 4;
        p.pixels()[i..i + 4].try_into().unwrap()
    }
    fn near(a: [u8; 4], rgb: [u8; 3], by: u8) -> bool {
        a[3] == 255 && [a[2], a[1], a[0]].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= by)
    }
    /// Los cuatro cuadrantes están en su sitio.
    fn check(p: &mut Picture, colors: [[u8; 3]; 4], by: u8, what: &str) {
        let (w, h) = p.size;
        let spots = [(w / 4, h / 4), (3 * w / 4, h / 4), (w / 4, 3 * h / 4), (3 * w / 4, 3 * h / 4)];
        for ((x, y), rgb) in spots.into_iter().zip(colors) {
            let seen = at(p, x, y);
            assert!(near(seen, rgb, by), "{what}, en {x},{y}: {seen:?} y no {rgb:?}");
        }
    }
    const COLORS: [[u8; 3]; 4] = [RED, GREEN, BLUE, SAND];
    const SIZE: (usize, usize) = (64, 48);

    fn plain_png() -> Vec<u8> {
        png(SIZE.0, SIZE.1, 8, 2, &quarters(SIZE.0, SIZE.1), &[])
    }

    #[test]
    fn cada_tipo_se_lee_entero_y_encogido() {
        let dir = Place::new("tipos");
        let (w, h) = SIZE;
        let rgb = quarters(w, h);
        let deep = points(w, h, |x, y| quarter(x, y, w, h).iter().flat_map(|v| [*v, *v]).collect());
        let index = points(w, h, |x, y| vec![(x >= w / 2) as u8 + 2 * (y >= h / 2) as u8]);
        let palette = (b"PLTE", COLORS.concat());
        let grays = points(w, h, |x, y| vec![[20, 90, 160, 230][(x >= w / 2) as usize + 2 * (y >= h / 2) as usize]]);
        let cases = [
            ("color.png", plain_png(), COLORS, 0),
            ("dieciseis.png", png(w, h, 16, 2, &deep, &[]), COLORS, 1),
            ("paleta.png", png(w, h, 8, 3, &index, &[palette]), COLORS, 0),
            ("grises.png", png(w, h, 8, 0, &grays, &[]), [[20; 3], [90; 3], [160; 3], [230; 3]], 0),
            ("plano.tif", tiff(w, h, &rgb, 1), COLORS, 0),
            ("camara.jpg", jpeg(&dir.at("previa.jpg"), SIZE, &rgb), COLORS, 6),
        ];
        for (name, data, colors, by) in cases {
            let s = open(&dir.put(name, &data));
            assert_eq!((s.raw, s.pose, s.cells), ((64, 48), Pose::default(), 1), "{name}");
            let mut all = s.read(whole(s.raw)).unwrap();
            assert_eq!(all.size, (64, 48));
            check(&mut all, colors, by, name);
            assert!(!sheer(&mut all), "{name}");
            let mut small = s.read(whole((16, 12))).unwrap();
            assert_eq!(small.size, (16, 12));
            check(&mut small, colors, by + 2, name);
        }
    }

    #[test]
    fn un_trozo_es_el_de_la_foto_entera() {
        let dir = Place::new("trozos");
        let shades = points(64, 48, |x, y| vec![(x * 4) as u8, (y * 5) as u8, (x + y) as u8]);
        let s = open(&dir.put("degradado.png", &png(64, 48, 8, 2, &shades, &[])));
        for level in [(64, 48), (40, 30)] {
            let mut all = s.read(whole(level)).unwrap();
            let part = Rect::new(9, 7, 21, 13);
            let mut piece = s.read(Want { level, part }).unwrap();
            assert_eq!(piece.size, (21, 13));
            for y in 0..13 {
                for x in 0..21 {
                    assert_eq!(at(&mut piece, x, y), at(&mut all, 9 + x, 7 + y), "{level:?} {x},{y}");
                }
            }
        }
    }

    #[test]
    fn ya_en_memoria_da_lo_mismo() {
        let dir = Place::new("memoria");
        let shades = points(64, 48, |x, y| vec![(x * 4) as u8, (y * 5) as u8, (x + y) as u8]);
        let path = dir.put("degradado.png", &png(64, 48, 8, 2, &shades, &[]));
        let mut s = open(&path);
        let want = Want { level: (40, 30), part: Rect::new(3, 2, 30, 20) };
        let before = s.read(want).unwrap().pixels().to_vec();
        s.hold((40, 30)).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(s.read(want).unwrap().pixels(), before);
        check_gradient(&mut s.read(whole((64, 48))).unwrap());
    }

    fn check_gradient(p: &mut Picture) {
        for (x, y) in [(0, 0), (63, 0), (0, 47), (63, 47), (30, 20)] {
            assert_eq!(at(p, x, y), [(x + y) as u8, (y * 5) as u8, (x * 4) as u8, 255], "{x},{y}");
        }
    }

    #[test]
    fn como_se_sostuvo_la_camara() {
        let dir = Place::new("orientacion");
        let shot = jpeg(&dir.at("previa.jpg"), SIZE, &quarters(SIZE.0, SIZE.1));
        for n in 1..=8 {
            let s = open(&dir.put(&format!("{n}.jpg"), &with_orientation(&shot, n)));
            // Se lee como está guardada: ponerla derecha es cosa de quien la enseña.
            assert_eq!((s.raw, s.pose), ((64, 48), Pose::from_exif(n)), "{n}");
        }
        let s = open(&dir.put("escaner.tif", &tiff(64, 48, &quarters(64, 48), 6)));
        assert_eq!(s.pose, Pose::from_exif(6));
    }

    #[test]
    fn lo_transparente_deja_ver_lo_de_detras() {
        let dir = Place::new("transparente");
        let half = points(64, 48, |x, _| if x < 32 { vec![200, 100, 50, 128] } else { vec![200, 100, 50, 0] });
        let s = open(&dir.put("mitad.png", &png(64, 48, 8, 6, &half, &[])));
        let mut p = s.read(whole((64, 48))).unwrap();
        assert!(sheer(&mut p));
        // El color va multiplicado por la opacidad.
        let seen = at(&mut p, 10, 10);
        assert!(seen.iter().zip([25, 50, 100, 128]).all(|(a, b)| a.abs_diff(b) <= 1), "{seen:?}");
        assert_eq!(at(&mut p, 50, 10), [0; 4]);
        // Uno solo entre todos también cuenta.
        let one = points(64, 48, |x, y| vec![9, 9, 9, if (x, y) == (63, 47) { 254 } else { 255 }]);
        let s = open(&dir.put("uno.png", &png(64, 48, 8, 6, &one, &[])));
        assert!(sheer(&mut s.read(whole((64, 48))).unwrap()));
    }

    #[test]
    fn los_colores_salen_como_dice_su_perfil() {
        let dir = Place::new("perfil");
        let shot = jpeg(&dir.at("previa.jpg"), SIZE, &quarters(SIZE.0, SIZE.1));
        let s = open(&dir.put("cambiado.jpg", &with_profile(&shot, &swapped_profile())));
        for level in [(64, 48), (32, 24)] {
            let mut p = s.read(whole(level)).unwrap();
            let (a, b) = (at(&mut p, level.0 / 4, level.1 / 4), at(&mut p, 3 * level.0 / 4, level.1 / 4));
            assert!(a[1] > 150 && a[2] < 110, "donde dice rojo se ve verde: {a:?}");
            assert!(b[2] > 150 && b[1] < 110, "donde dice verde se ve rojo: {b:?}");
        }
        // Un perfil que no se entiende no impide ver la foto.
        let s = open(&dir.put("roto.jpg", &with_profile(&shot, &swapped_profile()[..200])));
        check(&mut s.read(whole((64, 48))).unwrap(), COLORS, 6, "perfil roto");
    }

    #[test]
    fn por_que_no_se_puede_ver() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = Place::new("fallos");
        let c = Codecs::new().unwrap();
        let why = |p: PathBuf| c.open(&p).and_then(|s| s.read(whole(s.raw)).map(|_| ())).err();
        assert_eq!(why(dir.at("no-esta.jpg")), Some(Trouble::Gone));
        assert_eq!(why(dir.at("ni la carpeta").join("foto.jpg")), Some(Trouble::Gone));
        assert_eq!(why(dir.put("carta.jpg", b"Hola, esto no es una foto.")), Some(Trouble::Broken));
        assert_eq!(why(dir.put("vacia.png", b"")), Some(Trouble::Broken));
        assert_eq!(why(dir.put("cosa.xyz", b"Hola, esto no es una foto.")), Some(Trouble::Unknown));
        assert_eq!(why(dir.put("sin apellido", b"Hola, esto no es una foto.")), Some(Trouble::Unknown));
        // El nombre no manda: si dentro hay una foto, se ve.
        assert_eq!(why(dir.put("mal puesta.xyz", &plain_png())), None);
        let taken = dir.put("ocupada.png", &plain_png());
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&taken).unwrap();
        assert_eq!(why(taken.clone()), Some(Trouble::Denied));
        drop(held);
        assert_eq!(why(taken), None);
        // Dice medir una barbaridad.
        let mut lies = png(1, 1, 8, 2, &[0; 3], &[]);
        lies[16..24].copy_from_slice(&[0, 0, 0x75, 0x30, 0, 0, 0x75, 0x30]);
        let sum = crc(&lies[12..29]).to_be_bytes();
        lies[29..33].copy_from_slice(&sum);
        assert_eq!(why(dir.put("enorme.png", &lies)), Some(Trouble::Huge));
    }

    #[test]
    fn cortada_a_medias_no_rompe_nada() {
        let dir = Place::new("cortadas");
        let shot = jpeg(&dir.at("previa.jpg"), (640, 480), &quarters(640, 480));
        let png = png(640, 480, 8, 2, &quarters(640, 480), &[]);
        let c = Codecs::new().unwrap();
        for (name, data) in [("a.jpg", &shot), ("b.png", &png)] {
            for part in [1, 2, 3, 9] {
                let path = dir.put(name, &data[..data.len() * part / 10]);
                let got = c.open(&path).and_then(|s| s.read(whole(s.raw)).map(|_| s.raw));
                println!("{name}, {part}/10: {got:?}");
                assert!(matches!(got, Ok((640, 480)) | Err(Trouble::Broken)), "{name} {part}: {got:?}");
            }
        }
    }

    #[test]
    fn se_puede_borrar_mientras_esta_abierta() {
        let dir = Place::new("borrar");
        let path = dir.put("adios.png", &plain_png());
        let s = open(&path);
        std::fs::remove_file(&path).unwrap();
        check(&mut s.read(whole((64, 48))).unwrap(), COLORS, 0, "borrada");
    }

    #[test]
    fn de_un_icono_el_mayor() {
        let dir = Place::new("icono");
        let one = |side: usize, c: [u8; 3]| {
            (side as u8, png(side, side, 8, 6, &points(side, side, |_, _| [&c[..], &[255]].concat()), &[]))
        };
        let s = open(&dir.put("app.ico", &icon(&[one(16, RED), one(48, GREEN), one(32, BLUE)])));
        assert_eq!((s.raw, s.cells), ((48, 48), 1));
        assert!(near(at(&mut s.read(whole((48, 48))).unwrap(), 24, 24), GREEN, 0));
    }

    #[test]
    fn un_gif_se_lee_cuadro_a_cuadro() {
        let dir = Place::new("gif");
        let cell = |at: (u16, u16, u16, u16), hundredths, leaves, c: u8| gif_cell(at, hundredths, leaves, c);
        let film = [cell((0, 0, 20, 10), 5, 1, 1), cell((4, 2, 8, 6), 0, 2, 2), cell((10, 0, 10, 10), 12, 3, 3)];
        let s = open(&dir.put("pelicula.gif", &gif((20, 10), &film)));
        assert_eq!((s.raw, s.cells), ((20, 10), 3));
        let wanted = [
            (Rect::new(0, 0, 20, 10), Leaves::Itself, 50, RED),
            (Rect::new(4, 2, 8, 6), Leaves::Nothing, 100, GREEN),
            (Rect::new(10, 0, 10, 10), Leaves::Before, 120, BLUE),
        ];
        for (i, (at, leaves, lasts, rgb)) in wanted.into_iter().enumerate() {
            let c = s.cell(i as u32).unwrap();
            assert_eq!((c.at, c.leaves, c.lasts), (at, leaves, lasts), "{i}");
            assert_eq!(c.bgra.len() as i32, at.w * at.h * 4);
            let points = c.bgra.as_chunks::<4>().0;
            assert_eq!(points[0], [0; 4], "{i}: el primero no tapa");
            assert!(points[1..].iter().all(|p| *p == [rgb[2], rgb[1], rgb[0], 255]), "{i}");
        }
        assert!(s.cell(3).is_err());
        // Con un cuadro solo es una foto cualquiera.
        let s = open(&dir.put("quieto.gif", &gif((20, 10), &film[..1])));
        assert_eq!(s.cells, 1);
        let mut p = s.read(whole((20, 10))).unwrap();
        assert!(sheer(&mut p) && near(at(&mut p, 5, 5), RED, 0));
    }

    /// De un color, salvo su primer punto, que no tapa.
    fn gif_cell(at: (u16, u16, u16, u16), hundredths: u16, leaves: u8, c: u8) -> super::super::muestras::Cell {
        let mut points = vec![c; at.2 as usize * at.3 as usize];
        points[0] = 0;
        super::super::muestras::Cell { at, hundredths, leaves, points }
    }

    #[test]
    fn que_archivos_se_saben_leer() {
        let _dir = Place::new("tipos conocidos");
        let known = Codecs::new().unwrap().extensions();
        for e in ["jpg", "jpeg", "png", "gif", "bmp", "tif", "tiff", "ico"] {
            assert!(known.iter().any(|k| k == e), "{e}: {known:?}");
        }
        assert!(known.iter().all(|k| !k.is_empty() && !k.contains(['.', ',', '*']) && *k == k.to_lowercase()));
        assert!(!known.iter().any(|k| k == "txt"));
    }

    #[test]
    fn otros_formatos_que_trae_windows() {
        let dir = Place::new("otros");
        let bgr: Vec<u8> = quarters(64, 48).as_chunks::<3>().0.iter().flat_map(|[r, g, b]| [*b, *g, *r]).collect();
        for (name, kind) in [("mapa.bmp", GUID_ContainerFormatBmp), ("plano.tif", GUID_ContainerFormatTiff)] {
            encode(&dir.at(name), &kind, &GUID_WICPixelFormat24bppBGR, SIZE, &bgr);
            check(&mut open(&dir.at(name)).read(whole((64, 48))).unwrap(), COLORS, 0, name);
        }
    }
}
