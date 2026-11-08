//! Fond « verre dépoli » : ce qu'il y a derrière une fenêtre, flouté.
//!
//! On copie la zone de l'écran sous la fenêtre (les fenêtres « calque », dont les nôtres,
//! ne sont pas copiées), on la réduit, on la floute et on l'étire. Comme le calcul se fait
//! sur une toute petite image, il coûte une fraction de milliseconde ; on ne le refait que
//! quand le fond peut avoir changé. Le bitmap Direct2D n'est créé qu'au premier dessin.

use windows::Win32::Graphics::Direct2D::Common::{D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT, D2D_SIZE_U};
use windows::Win32::Graphics::Direct2D::{
    ID2D1BitmapBrush, ID2D1DCRenderTarget, D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_EXTEND_MODE_CLAMP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HDC, HGDIOBJ, SRCCOPY,
};
use windows_numerics::Matrix3x2;

pub struct Frost {
    /// Petite image floutée, en BGRA.
    data: Vec<u8>,
    small: (u32, u32),
    /// Taille de la zone d'origine en pixels : la petite image est étirée à cette taille.
    size: (i32, i32),
    /// Où placer la zone dans le repère de dessin.
    offset: (f32, f32),
    brush: Option<ID2D1BitmapBrush>,
}

impl Frost {
    /// Copie la zone `(x, y, w, h)` de l'écran et la floute ; `factor` est le rapport de
    /// réduction (plus il est grand, plus le flou est fort et rapide).
    pub fn capture(screen: HDC, x: i32, y: i32, w: i32, h: i32, factor: i32) -> Option<Frost> {
        if w <= 0 || h <= 0 {
            return None;
        }
        let f = factor.max(1);
        let (sw, sh) = (((w + f - 1) / f).max(1), ((h + f - 1) / f).max(1));
        let mut small = vec![[0f32; 3]; (sw * sh) as usize];
        unsafe {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(Some(screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let dc = CreateCompatibleDC(Some(screen));
            let old = SelectObject(dc, HGDIOBJ(dib.0));
            // Sans `CAPTUREBLT`, la copie de l'écran ignore les fenêtres « calque » : les
            // nôtres ne sont pas lues, et restent visibles dans les captures d'écran.
            let copied = BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY).is_ok();
            if copied {
                let src = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
                for sy in 0..sh {
                    for sx in 0..sw {
                        let (mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32);
                        for yy in (sy * f)..((sy + 1) * f).min(h) {
                            for xx in (sx * f)..((sx + 1) * f).min(w) {
                                let p = src[(yy * w + xx) as usize];
                                r += (p >> 16) & 255;
                                g += (p >> 8) & 255;
                                b += p & 255;
                                n += 1;
                            }
                        }
                        let n = n.max(1) as f32;
                        small[(sy * sw + sx) as usize] = [r as f32 / n, g as f32 / n, b as f32 / n];
                    }
                }
            }
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(dib.0));
            let _ = DeleteDC(dc);
            if !copied {
                return None;
            }
        }

        // Flou : trois passes de moyenne glissante, horizontale puis verticale.
        let mut scratch = small.clone();
        for _ in 0..3 {
            blur_pass(&small, &mut scratch, sw as usize, sh as usize, true);
            blur_pass(&scratch, &mut small, sw as usize, sh as usize, false);
        }
        let mut data = Vec::with_capacity((sw * sh * 4) as usize);
        for px in &small {
            data.extend_from_slice(&[px[2] as u8, px[1] as u8, px[0] as u8, 255]);
        }
        Some(Frost { data, small: (sw as u32, sh as u32), size: (w, h), offset: (0.0, 0.0), brush: None })
    }

    /// Place la zone dans le repère de dessin (coin supérieur gauche).
    pub fn at(mut self, left: f32, top: f32) -> Self {
        self.offset = (left, top);
        self.brush = None;
        self
    }

    /// Pinceau du fond flou (créé au premier appel, sur la cible de rendu liée).
    pub fn brush(&mut self, rt: &ID2D1DCRenderTarget) -> Option<ID2D1BitmapBrush> {
        if self.brush.is_none() {
            unsafe {
                let bitmap = rt
                    .CreateBitmap(
                        D2D_SIZE_U { width: self.small.0, height: self.small.1 },
                        Some(self.data.as_ptr() as *const core::ffi::c_void),
                        self.small.0 * 4,
                        &D2D1_BITMAP_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                            dpiX: 96.0,
                            dpiY: 96.0,
                        },
                    )
                    .ok()?;
                let brush = rt
                    .CreateBitmapBrush(
                        &bitmap,
                        Some(&D2D1_BITMAP_BRUSH_PROPERTIES {
                            extendModeX: D2D1_EXTEND_MODE_CLAMP,
                            extendModeY: D2D1_EXTEND_MODE_CLAMP,
                            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        }),
                        None,
                    )
                    .ok()?;
                // Les pixels de la petite image occupent toute la zone, à sa place.
                brush.SetTransform(&Matrix3x2 {
                    M11: self.size.0 as f32 / self.small.0 as f32,
                    M12: 0.0,
                    M21: 0.0,
                    M22: self.size.1 as f32 / self.small.1 as f32,
                    M31: self.offset.0,
                    M32: self.offset.1,
                });
                self.brush = Some(brush);
            }
        }
        self.brush.clone()
    }
}

/// Une passe de flou par moyenne glissante (rayon 2, bords prolongés), horizontale ou verticale.
fn blur_pass(src: &[[f32; 3]], dst: &mut [[f32; 3]], w: usize, h: usize, horizontal: bool) {
    const R: isize = 2;
    let (len, lines) = if horizontal { (w as isize, h) } else { (h as isize, w) };
    for line in 0..lines {
        let at = |i: isize| {
            let i = i.clamp(0, len - 1) as usize;
            if horizontal { line * w + i } else { i * w + line }
        };
        for i in 0..len {
            let mut sum = [0f32; 3];
            for k in -R..=R {
                let p = src[at(i + k)];
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
            }
            let n = (2 * R + 1) as f32;
            dst[at(i)] = [sum[0] / n, sum[1] / n, sum[2] / n];
        }
    }
}
