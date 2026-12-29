#[tauri::command(async)]
pub fn list_system_fonts() -> Vec<String> {
    let mut fonts = std::collections::BTreeSet::new();

    #[cfg(windows)]
    {
        for f in enumerate_windows_fonts_gdi() {
            fonts.insert(f);
        }
    }

    if fonts.is_empty() {
        for preset in [
            "Yu Gothic UI",
            "Meiryo",
            "Microsoft YaHei UI",
            "Segoe UI",
            "Noto Sans JP",
            "Noto Sans SC",
        ] {
            fonts.insert(preset.to_string());
        }
    }

    fonts.into_iter().collect()
}

#[cfg(windows)]
fn enumerate_windows_fonts_gdi() -> Vec<String> {
    use std::collections::BTreeSet;
    use std::ffi::c_void;

    const LF_FACESIZE: usize = 32;
    const DEFAULT_CHARSET: u8 = 1;

    #[repr(C)]
    struct LogFontW {
        lf_height: i32,
        lf_width: i32,
        lf_escapement: i32,
        lf_orientation: i32,
        lf_weight: i32,
        lf_italic: u8,
        lf_underline: u8,
        lf_strike_out: u8,
        lf_char_set: u8,
        lf_out_precision: u8,
        lf_clip_precision: u8,
        lf_quality: u8,
        lf_pitch_and_family: u8,
        lf_face_name: [u16; LF_FACESIZE],
    }

    type EnumFontFamExProcW = unsafe extern "system" fn(
        lpelfe: *const LogFontW,
        lpntme: *const c_void,
        font_type: u32,
        lparam: isize,
    ) -> i32;

    #[link(name = "user32")]
    extern "system" {
        fn GetDC(hwnd: *mut c_void) -> *mut c_void;
        fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
    }

    #[link(name = "gdi32")]
    extern "system" {
        fn EnumFontFamiliesExW(
            hdc: *mut c_void,
            lp_logfont: *const LogFontW,
            lp_proc: EnumFontFamExProcW,
            lparam: isize,
            dw_flags: u32,
        ) -> i32;
    }

    unsafe extern "system" fn callback(
        lpelfe: *const LogFontW,
        _lpntme: *const c_void,
        _font_type: u32,
        lparam: isize,
    ) -> i32 {
        if lpelfe.is_null() || lparam == 0 {
            return 1;
        }
        let set = &mut *(lparam as *mut BTreeSet<String>);
        let face = &(*lpelfe).lf_face_name;
        let len = face.iter().position(|&c| c == 0).unwrap_or(face.len());
        if len > 0 {
            let name = String::from_utf16_lossy(&face[..len]);
            let trimmed = name.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('@') {
                set.insert(trimmed.to_string());
            }
        }
        1
    }

    let mut set: BTreeSet<String> = BTreeSet::new();
    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if !hdc.is_null() {
            let lf = LogFontW {
                lf_height: 0,
                lf_width: 0,
                lf_escapement: 0,
                lf_orientation: 0,
                lf_weight: 0,
                lf_italic: 0,
                lf_underline: 0,
                lf_strike_out: 0,
                lf_char_set: DEFAULT_CHARSET,
                lf_out_precision: 0,
                lf_clip_precision: 0,
                lf_quality: 0,
                lf_pitch_and_family: 0,
                lf_face_name: [0; LF_FACESIZE],
            };
            EnumFontFamiliesExW(
                hdc,
                &lf,
                callback,
                (&mut set as *mut BTreeSet<String>) as isize,
                0,
            );
            ReleaseDC(std::ptr::null_mut(), hdc);
        }
    }
    set.into_iter().collect()
}

#[cfg(test)]
mod font_tests {
    use super::*;

    #[test]
    fn test_list_system_fonts_unicode() {
        let fonts = list_system_fonts();
        println!("Found {} system fonts", fonts.len());
        assert!(fonts.len() > 10, "should enumerate Windows system fonts");
        let loli: Vec<_> = fonts.iter().filter(|f| f.contains("萝莉")).collect();
        println!("Matching 萝莉 fonts: {:?}", loli);
    }
}
