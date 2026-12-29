use std::ptr::{null, null_mut};
use windows::core::{IUnknown, Interface};
use windows_sys::{
    Win32::{
        Foundation::{HWND, POINT, SIZE},
        Graphics::{Gdi::*, GdiPlus::*},
        UI::{
            Shell::SHCreateMemStream,
            WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow},
        },
    },
    core::w,
};

pub struct Engine(usize);
impl Engine {
    pub fn start() -> Self {
        let mut token = 0;
        let options = GdiplusStartupInput {
            GdiplusVersion: 1,
            SuppressExternalCodecs: 1,
            ..Default::default()
        };
        assert_eq!(
            unsafe { GdiplusStartup(&mut token, &options, null_mut()) },
            0
        );
        Self(token)
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) }
    }
}

pub struct Cover {
    image: *mut GpImage,
    _stream: IUnknown,
    width: f32,
    height: f32,
}
impl Cover {
    pub fn load(bytes: Vec<u8>) -> Option<Self> {
        if bytes.is_empty() {
            return None;
        }
        unsafe {
            let stream = SHCreateMemStream(bytes.as_ptr(), bytes.len() as u32);
            if stream.is_null() {
                return None;
            }
            let stream = IUnknown::from_raw(stream);
            let mut bitmap = null_mut();
            if GdipCreateBitmapFromStream(stream.as_raw(), &mut bitmap) != 0 {
                return None;
            }
            let (mut w, mut h) = (0, 0);
            GdipGetImageWidth(bitmap.cast(), &mut w);
            GdipGetImageHeight(bitmap.cast(), &mut h);
            if w == 0 || h == 0 || w > 4096 || h > 4096 {
                GdipDisposeImage(bitmap.cast());
                return None;
            }
            Some(Self {
                image: bitmap.cast(),
                _stream: stream,
                width: w as f32,
                height: h as f32,
            })
        }
    }
}
impl Drop for Cover {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.image);
        }
    }
}

// A top-down premultiplied BGRA surface shared by GDI+ and UpdateLayeredWindow.
pub struct Canvas {
    dc: HDC,
    old: HGDIOBJ,
    dib: HBITMAP,
    image: *mut GpImage,
    g: *mut GpGraphics,
    size: SIZE,
}
impl Canvas {
    pub fn new(width: f32, height: f32, scale: f32) -> Self {
        let (w, h) = (
            (width * scale).ceil() as i32,
            (height * scale).ceil() as i32,
        );
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as _,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let dib = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!dib.is_null() && !dc.is_null());
            let old = SelectObject(dc, dib);
            let mut img = null_mut();
            const PARGB: i32 = 0x000e200b;
            assert_eq!(
                GdipCreateBitmapFromScan0(w, h, w * 4, PARGB, bits.cast(), &mut img),
                0
            );
            let mut g = null_mut();
            assert_eq!(GdipGetImageGraphicsContext(img.cast(), &mut g), 0);
            GdipGraphicsClear(g, 0);
            GdipSetPageUnit(g, UnitPixel);
            GdipScaleWorldTransform(g, scale, scale, MatrixOrderPrepend);
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias8x8);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
            Self {
                dc,
                old,
                dib,
                image: img.cast(),
                g,
                size: SIZE { cx: w, cy: h },
            }
        }
    }
    pub fn present(&self, hwnd: HWND, center: i32, top: i32) {
        let pos = POINT {
            x: center - self.size.cx / 2,
            y: top,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as _,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as _,
        };
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &pos,
                &self.size,
                self.dc,
                &POINT::default(),
                0,
                &blend,
                ULW_ALPHA,
            );
        }
    }
    #[cfg(test)]
    pub fn save(&self, path: &str) {
        let file: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let png = windows_sys::core::GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e);
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            assert_eq!(
                GdipSaveImageToFile(self.image, file.as_ptr(), &png, null()),
                0
            );
        }
    }
    pub fn translate(&self, x: f32, y: f32) {
        unsafe {
            GdipTranslateWorldTransform(self.g, x, y, MatrixOrderPrepend);
        }
    }
    pub fn scale(&self, s: f32) {
        unsafe {
            GdipScaleWorldTransform(self.g, s, s, MatrixOrderPrepend);
        }
    }
    fn path(&self, [x, y, w, h]: [f32; 4], radius: f32) -> *mut GpPath {
        let d = (radius * 2.).min(w).min(h);
        let mut p = null_mut();
        unsafe {
            GdipCreatePath(FillModeWinding, &mut p);
            for (a, b, t) in [
                (x, y, 180.),
                (x + w - d, y, 270.),
                (x + w - d, y + h - d, 0.),
                (x, y + h - d, 90.),
            ] {
                GdipAddPathArc(p, a, b, d, d, t, 90.);
            }
            GdipClosePathFigure(p);
        }
        p
    }
    pub fn rect(&self, area: [f32; 4], r: f32, color: u32) {
        self.gradient(area, r, color, color);
    }
    pub fn gradient(&self, area: [f32; 4], r: f32, c: u32, end: u32) {
        let [x, y, w, h] = area;
        if w <= 0. || h <= 0. {
            return;
        }
        unsafe {
            let p = self.path(area, r);
            let brush = if c == end {
                let mut fill = null_mut();
                GdipCreateSolidFill(c, &mut fill);
                fill.cast()
            } else {
                let mut fill = null_mut();
                GdipCreateLineBrushFromRect(
                    &RectF {
                        X: x,
                        Y: y,
                        Width: w,
                        Height: h,
                    },
                    c,
                    end,
                    LinearGradientModeVertical,
                    WrapModeTileFlipXY,
                    &mut fill,
                );
                fill.cast()
            };
            GdipFillPath(self.g, brush, p);
            GdipDeleteBrush(brush);
            GdipDeletePath(p);
        }
    }
    pub fn circle(&self, x: f32, y: f32, r: f32, c: u32) {
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(c, &mut brush);
            GdipFillEllipse(self.g, brush.cast(), x - r, y - r, r * 2., r * 2.);
            GdipDeleteBrush(brush.cast());
        }
    }
    pub fn arc(&self, center: [f32; 2], r: f32, angles: [f32; 2], width: f32, c: u32) {
        unsafe {
            let mut pen = null_mut();
            GdipCreatePen1(c, width, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapRound);
            GdipDrawArc(
                self.g,
                pen,
                center[0] - r,
                center[1] - r,
                r * 2.,
                r * 2.,
                angles[0],
                angles[1],
            );
            GdipDeletePen(pen);
        }
    }
    pub fn polygon(&self, points: &[(f32, f32)], c: u32) {
        let pts: Vec<_> = points.iter().map(|&(x, y)| PointF { X: x, Y: y }).collect();
        unsafe {
            let mut brush = null_mut();
            GdipCreateSolidFill(c, &mut brush);
            GdipFillPolygon2(self.g, brush.cast(), pts.as_ptr(), pts.len() as _);
            GdipDeleteBrush(brush.cast());
        }
    }
    pub fn text(&self, text: &str, area: [f32; 4], size: f32, bold: bool, center: bool, c: u32) {
        let [x, y, w, h] = area;
        let s: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let mut family = null_mut();
            let mut font = null_mut();
            let mut brush = null_mut();
            let mut format = null_mut();
            let name = if bold {
                w!("Segoe UI Semibold")
            } else {
                w!("Segoe UI")
            };
            if GdipCreateFontFamilyFromName(name, null_mut(), &mut family) != 0 {
                GdipGetGenericFontFamilySansSerif(&mut family);
            }
            GdipCreateFont(family, size, FontStyleRegular, UnitPixel, &mut font);
            GdipCreateSolidFill(c, &mut brush);
            GdipCreateStringFormat(StringFormatFlagsNoWrap, 0, &mut format);
            GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            GdipSetStringFormatLineAlign(format, StringAlignmentCenter);
            if center {
                GdipSetStringFormatAlign(format, StringAlignmentCenter);
            }
            GdipDrawString(
                self.g,
                s.as_ptr(),
                s.len() as _,
                font,
                &RectF {
                    X: x,
                    Y: y,
                    Width: w,
                    Height: h,
                },
                format,
                brush.cast(),
            );
            GdipDeleteStringFormat(format);
            GdipDeleteBrush(brush.cast());
            GdipDeleteFont(font);
            GdipDeleteFontFamily(family);
        }
    }
    pub fn clip(&self, area: [f32; 4], radius: f32) -> u32 {
        unsafe {
            let mut state = 0;
            GdipSaveGraphics(self.g, &mut state);
            let path = self.path(area, radius);
            GdipSetClipPath(self.g, path, CombineModeIntersect);
            GdipDeletePath(path);
            state
        }
    }
    pub fn restore(&self, state: u32) {
        unsafe {
            GdipRestoreGraphics(self.g, state);
        }
    }
    pub fn cover(&self, cover: &Cover, x: f32, y: f32, size: f32) {
        let side = cover.width.min(cover.height);
        unsafe {
            GdipSetInterpolationMode(self.g, InterpolationModeHighQualityBicubic);
            GdipDrawImageRectRect(
                self.g,
                cover.image,
                x,
                y,
                size,
                size,
                (cover.width - side) / 2.,
                (cover.height - side) / 2.,
                side,
                side,
                UnitPixel,
                null(),
                0,
                null_mut(),
            );
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.image);
            SelectObject(self.dc, self.old);
            DeleteObject(self.dib);
            DeleteDC(self.dc);
        }
    }
}
