//! Ícone na bandeja do sistema (área de notificação), com `Shell_NotifyIconW`.
//!
//! Aqui fica só o Win32: criar o `HICON` a partir de pixels, pôr e tirar o ícone.
//! O desenho vem de `app::draw_tray_icon`, e os cliques chegam ao `wndproc` pela
//! mensagem `callback` de `add`.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
    DeleteObject, GetDC, ReleaseDC,
};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Id do único ícone deste programa na bandeja.
const TRAY_ID: u32 = 1;

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
    nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = TRAY_ID;
    nid
}

/// Põe o ícone na bandeja. Os cliques chegam a `hwnd` como a mensagem `callback`,
/// com o evento do mouse (`WM_LBUTTONUP`, `WM_RBUTTONUP`…) no `lParam`.
/// Falha se a barra de tarefas ainda não existir; ela avisa com `TaskbarCreated`.
pub fn add(hwnd: HWND, icon: HICON, callback: u32, tip: &str) -> bool {
    let mut nid = data(hwnd);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = callback;
    nid.hIcon = icon;
    // A dica tem no máximo 127 caracteres mais o zero final.
    for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
        *dst = src;
    }
    unsafe { Shell_NotifyIconW(NIM_ADD, &nid) != 0 }
}

pub fn remove(hwnd: HWND) {
    let nid = data(hwnd);
    unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
}

/// Cria um ícone de `size`×`size` a partir de pixels BGRA com alpha **não**
/// pré-multiplicado, que é o que os ícones de 32 bits esperam.
/// Libere com `DestroyIcon`.
pub fn icon_from_bgra(bgra: &[u8], size: i32) -> HICON {
    unsafe {
        let screen = GetDC(null_mut());
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size; // de cima para baixo
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut bits = null_mut();
        let color = CreateDIBSection(screen, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        ReleaseDC(null_mut(), screen);
        if color.is_null() || bits.is_null() {
            return null_mut();
        }
        let len = (size * size * 4) as usize;
        std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, len.min(bgra.len()));
        // Com alpha no bitmap de cor, a máscara é ignorada, mas precisa existir.
        let mask = CreateBitmap(size, size, 1, 1, null());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        // O ícone guarda uma cópia dos bitmaps.
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}
