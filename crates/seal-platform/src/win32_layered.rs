use std::cell::Cell;
use std::ffi::c_void;
use std::io;
use std::iter;
use std::ptr;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HANDLE, HINSTANCE, HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetWindowLongPtrW, UpdateLayeredWindowIndirect, GWL_EXSTYLE,
    GWL_STYLE, HMENU, ULW_ALPHA, UPDATELAYEREDWINDOWINFO, WS_EX_LAYERED, WS_EX_TOOLWINDOW,
    WS_POPUP,
};

use crate::win32_window::RectPx;

pub struct LayeredSurface {
    width: u32,
    height: u32,
    mem_dc: HDC,
    bitmap: HBITMAP,
    prev_obj: HGDIOBJ,
    bits: *mut u8,
    needs_full_present: Cell<bool>,
}

impl LayeredSurface {
    pub fn new(width: u32, height: u32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);

        let mem_dc = unsafe { CreateCompatibleDC(HDC(0)) };
        if mem_dc.is_invalid() {
            return Err(format!(
                "CreateCompatibleDC failed: {}",
                io::Error::last_os_error()
            ));
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [Default::default()],
        };

        let mut bits: *mut c_void = ptr::null_mut();
        let bitmap = match unsafe {
            CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, HANDLE(0), 0)
        } {
            Ok(bmp) if !bmp.is_invalid() => bmp,
            Ok(_) => {
                unsafe {
                    let _ = DeleteDC(mem_dc);
                }
                return Err("CreateDIBSection returned an invalid HBITMAP".to_owned());
            }
            Err(err) => {
                unsafe {
                    let _ = DeleteDC(mem_dc);
                }
                return Err(format!("CreateDIBSection failed: {err}"));
            }
        };

        if bits.is_null() {
            unsafe {
                let _ = DeleteObject(bitmap);
                let _ = DeleteDC(mem_dc);
            }
            return Err("CreateDIBSection returned a null pixel pointer".to_owned());
        }

        let prev_obj = unsafe { SelectObject(mem_dc, bitmap) };
        if prev_obj.is_invalid() {
            unsafe {
                let _ = DeleteObject(bitmap);
                let _ = DeleteDC(mem_dc);
            }
            return Err("SelectObject failed for DIB section".to_owned());
        }

        let byte_len = (w as usize) * (h as usize) * 4;
        unsafe {
            ptr::write_bytes(bits.cast::<u8>(), 0, byte_len);
        }

        Ok(Self {
            width: w,
            height: h,
            mem_dc,
            bitmap,
            prev_obj,
            bits: bits.cast::<u8>(),
            needs_full_present: Cell::new(true),
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn needs_full_present(&self) -> bool {
        self.needs_full_present.get()
    }

    pub fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return Ok(());
        }
        *self = Self::new(w, h)?;
        Ok(())
    }

    pub fn pixels(&self) -> &[u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts(self.bits, len) }
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        let len = (self.width as usize) * (self.height as usize) * 4;
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }

    pub fn present(
        &self,
        hwnd: HWND,
        win_x: i32,
        win_y: i32,
        dirty: Option<RectPx>,
    ) -> Result<(), String> {
        let full_required = self.needs_full_present.get();
        let dirty_rect = if full_required {
            None
        } else {
            match dirty {
                Some(r) => {
                    let left = r.x.clamp(0, self.width as i32);
                    let top = r.y.clamp(0, self.height as i32);
                    let right = r.x.saturating_add(r.width).clamp(left, self.width as i32);
                    let bottom = r.y.saturating_add(r.height).clamp(top, self.height as i32);
                    if left >= right || top >= bottom {
                        return Ok(());
                    }
                    Some(RECT {
                        left,
                        top,
                        right,
                        bottom,
                    })
                }
                None => None,
            }
        };

        let dst = POINT { x: win_x, y: win_y };
        let size = SIZE {
            cx: self.width as i32,
            cy: self.height as i32,
        };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let prc_dirty = dirty_rect
            .as_ref()
            .map_or(ptr::null(), |r| r as *const RECT);

        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC(0),
            pptDst: &dst,
            psize: &size,
            hdcSrc: self.mem_dc,
            pptSrc: &src,
            crKey: COLORREF(0),
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: prc_dirty,
        };

        let ok = unsafe { UpdateLayeredWindowIndirect(hwnd, &info) }.as_bool();
        if !ok {
            let err = io::Error::last_os_error();
            let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
            let st = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) };
            return Err(format!(
                "UpdateLayeredWindowIndirect failed: {err} (hwnd={:?}, ex_style=0x{ex:x}, style=0x{st:x}, dst=({win_x},{win_y}), size={}x{}, dirty={dirty_rect:?})",
                hwnd.0, self.width, self.height
            ));
        }

        self.needs_full_present.set(false);
        Ok(())
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                if !self.prev_obj.is_invalid() {
                    SelectObject(self.mem_dc, self.prev_obj);
                }
                if !self.bitmap.is_invalid() {
                    let _ = DeleteObject(self.bitmap);
                }
                let _ = DeleteDC(self.mem_dc);
            } else if !self.bitmap.is_invalid() {
                let _ = DeleteObject(self.bitmap);
            }
        }
    }
}

pub struct HiddenLayeredWindow {
    hwnd: HWND,
}

impl HiddenLayeredWindow {
    pub fn new(width: i32, height: i32) -> Result<Self, String> {
        let class_w: Vec<u16> = "STATIC".encode_utf16().chain(iter::once(0)).collect();
        let title_w: Vec<u16> = "fok_layered_test"
            .encode_utf16()
            .chain(iter::once(0))
            .collect();
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                WS_POPUP,
                0,
                0,
                width.max(1),
                height.max(1),
                HWND(0),
                HMENU(0),
                HINSTANCE(0),
                None,
            )
        };
        if hwnd.0 == 0 {
            return Err(format!(
                "CreateWindowExW failed: {}",
                io::Error::last_os_error()
            ));
        }
        Ok(Self { hwnd })
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }
}

impl Drop for HiddenLayeredWindow {
    fn drop(&mut self) {
        if self.hwnd.0 != 0 {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}
