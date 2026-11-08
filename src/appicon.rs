//! Icône de l'application : le dessin vectoriel (SVG 512 × 512) est reproduit avec
//! Direct2D à la taille demandée, puis converti en icône Windows. Pas de fichier
//! `.ico` à embarquer, et l'icône est nette à toutes les tailles.

use windows_numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

fn color(hex: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((hex >> 16) & 255) as f32 / 255.0,
        g: ((hex >> 8) & 255) as f32 / 255.0,
        b: (hex & 255) as f32 / 255.0,
        a: alpha,
    }
}

/// Le même dessin en XAML (sans le halo radial, que WinUI 3 ne sait pas peindre) pour la
/// barre de titre : un `Viewbox` le met à l'échelle sans perte.
pub const XAML: &str = r##"<Viewbox Width="20" Height="20" Margin="14,0,0,0" VerticalAlignment="Center">
      <Canvas Width="512" Height="512">
        <Path Data="M384 16H128C66.1441 16 16 66.1441 16 128V384C16 445.856 66.1441 496 128 496H384C445.856 496 496 445.856 496 384V128C496 66.1441 445.856 16 384 16Z">
          <Path.Fill><LinearGradientBrush MappingMode="Absolute" StartPoint="0,0" EndPoint="512,512"><GradientStop Color="#18181B" Offset="0"/><GradientStop Color="#0F0F10" Offset="1"/></LinearGradientBrush></Path.Fill>
        </Path>
        <Path Data="M128 20H384C443.647 20 492 68.3532 492 128V384C492 443.647 443.647 492 384 492H128C68.3532 492 20 443.647 20 384V128C20 68.3532 68.3532 20 128 20Z" StrokeThickness="8">
          <Path.Stroke><LinearGradientBrush MappingMode="Absolute" StartPoint="256,16" EndPoint="256,496"><GradientStop Color="#24FFFFFF" Offset="0"/><GradientStop Color="#08FFFFFF" Offset="1"/></LinearGradientBrush></Path.Stroke>
        </Path>
        <Path Data="M133 152H266M133 360H266" Stroke="#F4F4F5" StrokeThickness="30" StrokeStartLineCap="Round" StrokeEndLineCap="Round"/>
        <Path Data="M380 152C380 169.673 365.673 184 348 184C330.327 184 316 169.673 316 152C316 134.327 330.327 120 348 120C365.673 120 380 134.327 380 152ZM380 360C380 377.673 365.673 392 348 392C330.327 392 316 377.673 316 360C316 342.327 330.327 328 348 328C365.673 328 380 342.327 380 360Z" Stroke="#F4F4F5" StrokeThickness="28"/>
        <Path Data="M164 302C189.405 302 210 281.405 210 256C210 230.595 189.405 210 164 210C138.595 210 118 230.595 118 256C118 281.405 138.595 302 164 302Z">
          <Path.Fill><LinearGradientBrush MappingMode="Absolute" StartPoint="118,210" EndPoint="394,302"><GradientStop Color="#FF8A6B" Offset="0"/><GradientStop Color="#FF714D" Offset="1"/></LinearGradientBrush></Path.Fill>
        </Path>
        <Path Data="M254 256H379" StrokeThickness="30" StrokeStartLineCap="Round" StrokeEndLineCap="Round">
          <Path.Stroke><LinearGradientBrush MappingMode="Absolute" StartPoint="118,210" EndPoint="394,302"><GradientStop Color="#FF8A6B" Offset="0"/><GradientStop Color="#FF714D" Offset="1"/></LinearGradientBrush></Path.Stroke>
        </Path>
      </Canvas>
    </Viewbox>"##;

/// Dessin de l'icône dans un bitmap 32 bits en alpha « droit » (non prémultiplié).
struct Rendered {
    dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u32,
    size: i32,
}

impl Rendered {
    fn pixels(&self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.size * self.size) as usize) }
    }
}

impl Drop for Rendered {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.dib.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

fn render(size: i32) -> Option<Rendered> {
    let size = size.clamp(16, 1024);
    unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
        let rt = factory
            .CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            })
            .ok()?;

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let Ok(dib) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(dc);
            return None;
        };
        let old = SelectObject(dc, HGDIOBJ(dib.0));
        let rendered = Rendered { dc, dib, old, bits: bits as *mut u32, size };
        draw(&factory, &rt, dc, size)?;

        // Direct2D écrit en alpha prémultiplié ; icônes et PNG attendent de l'alpha « droit ».
        for p in rendered.pixels().iter_mut() {
            let a = *p >> 24;
            if a > 0 && a < 255 {
                let un = |c: u32| ((c * 255 + a / 2) / a).min(255);
                *p = a << 24 | un((*p >> 16) & 255) << 16 | un((*p >> 8) & 255) << 8 | un(*p & 255);
            }
        }
        Some(rendered)
    }
}

/// Icône Windows de la taille demandée (en pixels), `None` si le dessin échoue.
pub fn hicon(size: i32) -> Option<HICON> {
    let rendered = render(size)?;
    unsafe {
        let mask = CreateBitmap(rendered.size, rendered.size, 1, 1, None);
        let info = ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: rendered.dib };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}

/// Écrit les images du paquet MSIX (tuiles, icône du menu Démarrer, de la barre des tâches
/// et du Store) dans `dir`, à toutes les échelles et tailles demandées par Windows.
pub fn export_assets(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    // (nom de base, taille à 100 %) pour les images à échelles ; Windows choisit selon l'écran.
    let scaled = [("Square44x44Logo", 44), ("Square150x150Logo", 150), ("StoreLogo", 50)];
    let mut jobs: Vec<(String, i32)> = Vec::new();
    for (name, base) in scaled {
        for scale in [100, 125, 150, 200, 400] {
            jobs.push((format!("{name}.scale-{scale}.png"), (base * scale + 50) / 100));
        }
    }
    // Icône de la liste d'applications et de la barre des tâches, avec et sans plaque.
    for target in [16, 24, 32, 48, 256] {
        jobs.push((format!("Square44x44Logo.targetsize-{target}.png"), target));
        jobs.push((format!("Square44x44Logo.targetsize-{target}_altform-unplated.png"), target));
    }
    for (file, size) in jobs {
        let rendered = render(size).ok_or_else(|| std::io::Error::other("rendu de l'icône impossible"))?;
        let rgba: Vec<u8> = rendered
            .pixels()
            .iter()
            .flat_map(|p| [(*p >> 16) as u8, (*p >> 8) as u8, *p as u8, (*p >> 24) as u8])
            .collect();
        std::fs::write(dir.join(file), crate::png::encode_rgba(size as u32, size as u32, &rgba))?;
    }
    Ok(())
}

/// Dessine l'icône (repère 512 × 512, mis à l'échelle).
unsafe fn draw(
    factory: &ID2D1Factory,
    rt: &windows::Win32::Graphics::Direct2D::ID2D1DCRenderTarget,
    dc: windows::Win32::Graphics::Gdi::HDC,
    size: i32,
) -> Option<()> {
    unsafe {
        rt.BindDC(dc, &RECT { left: 0, top: 0, right: size, bottom: size }).ok()?;
        rt.BeginDraw();
        rt.Clear(Some(&color(0, 0.0)));
        let k = size as f32 / 512.0;
        rt.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });

        let stops = |a: (u32, f32), b: (u32, f32)| [
            D2D1_GRADIENT_STOP { position: 0.0, color: color(a.0, a.1) },
            D2D1_GRADIENT_STOP { position: 1.0, color: color(b.0, b.1) },
        ];
        let linear = |from: (f32, f32), to: (f32, f32), s: [D2D1_GRADIENT_STOP; 2]| {
            let collection = rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            rt.CreateLinearGradientBrush(
                &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: Vector2 { X: from.0, Y: from.1 },
                    endPoint: Vector2 { X: to.0, Y: to.1 },
                },
                None,
                &collection,
            )
            .ok()
        };
        let v = |x: f32, y: f32| Vector2 { X: x, Y: y };

        // Fond : carré arrondi sombre, halo clair en haut, liseré dégradé.
        let background = linear((0.0, 0.0), (512.0, 512.0), stops((0x18181B, 1.0), (0x0F0F10, 1.0)))?;
        let plate = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 16.0, top: 16.0, right: 496.0, bottom: 496.0 }, radiusX: 112.0, radiusY: 112.0 };
        rt.FillRoundedRectangle(&plate, &background);

        let halo_stops = stops((0xF4F4F5, 0.09), (0xF4F4F5, 0.0));
        let halo_collection = rt.CreateGradientStopCollection(&halo_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
        let halo = rt
            .CreateRadialGradientBrush(
                &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v(256.0, 128.0), gradientOriginOffset: v(0.0, 0.0), radiusX: 272.0, radiusY: 272.0 },
                None,
                &halo_collection,
            )
            .ok()?;
        rt.FillRoundedRectangle(&plate, &halo);

        let rim = linear((256.0, 16.0), (256.0, 496.0), stops((0xFFFFFF, 0.14), (0xFFFFFF, 0.03)))?;
        let rim_rect = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 20.0, top: 20.0, right: 492.0, bottom: 492.0 }, radiusX: 108.0, radiusY: 108.0 };
        rt.DrawRoundedRectangle(&rim_rect, &rim, 8.0, None);

        // Motif : deux lignes et deux anneaux clairs, une pastille et un trait orange.
        let round = factory
            .CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )
            .ok()?;
        let light = rt.CreateSolidColorBrush(&color(0xF4F4F5, 1.0), None).ok()?;
        for y in [152.0, 360.0] {
            rt.DrawLine(v(133.0, y), v(266.0, y), &light, 30.0, &round);
            rt.DrawEllipse(&D2D1_ELLIPSE { point: v(348.0, y), radiusX: 32.0, radiusY: 32.0 }, &light, 28.0, None);
        }
        let orange = linear((118.0, 210.0), (394.0, 302.0), stops((0xFF8A6B, 1.0), (0xFF714D, 1.0)))?;
        rt.FillEllipse(&D2D1_ELLIPSE { point: v(164.0, 256.0), radiusX: 46.0, radiusY: 46.0 }, &orange);
        rt.DrawLine(v(254.0, 256.0), v(379.0, 256.0), &orange, 30.0, &round);

        rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        rt.EndDraw(None, None).ok()?;
        Some(())
    }
}
