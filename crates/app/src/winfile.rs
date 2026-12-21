use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::ptr;

#[repr(C)]
struct OpenFileNameW {
    l_struct_size: u32,
    hwnd_owner: *mut c_void,
    h_instance: *mut c_void,
    lpstr_filter: *const u16,
    lpstr_custom_filter: *mut u16,
    n_max_cust_filter: u32,
    n_filter_index: u32,
    lpstr_file: *mut u16,
    n_max_file: u32,
    lpstr_file_title: *mut u16,
    n_max_file_title: u32,
    lpstr_initial_dir: *const u16,
    lpstr_title: *const u16,
    flags: u32,
    n_file_offset: u16,
    n_file_extension: u16,
    lpstr_def_ext: *const u16,
    l_cust_data: isize,
    lpfn_hook: *mut c_void,
    lp_template_name: *const u16,
    pv_reserved: *mut c_void,
    dw_reserved: u32,
    flags_ex: u32,
}

#[link(name = "comdlg32")]
unsafe extern "system" {
    fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    fn GetSaveFileNameW(ofn: *mut OpenFileNameW) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetActiveWindow() -> *mut c_void;
    fn GetForegroundWindow() -> *mut c_void;
}

fn owner_hwnd() -> *mut c_void {
    let h = unsafe { GetActiveWindow() };
    if h.is_null() {
        unsafe { GetForegroundWindow() }
    } else {
        h
    }
}

const OFN_OVERWRITEPROMPT: u32 = 0x0000_0002;
const OFN_HIDEREADONLY: u32 = 0x0000_0004;
const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
const OFN_EXPLORER: u32 = 0x0008_0000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

const MODEL_FILTER: &str = "model files\0*.qmodel;*.umodel;*.xml\0All files\0*.*\0\0";
const NEW_MODEL_FILTER: &str = "qmodel (*.qmodel)\0*.qmodel\0umodel (*.umodel)\0*.umodel\0\0";

fn run_dialog(
    save: bool,
    title: &str,
    start_dir: &Path,
    initial_name: Option<&str>,
    def_ext: Option<&str>,
    filter: &str,
) -> Option<(PathBuf, u32)> {
    let mut file_buf = vec![0u16; 4096];
    if let Some(name) = initial_name {
        for (i, c) in name.encode_utf16().enumerate() {
            if i + 1 < file_buf.len() {
                file_buf[i] = c;
            }
        }
    }
    let filter_w = wide(filter);
    let title_w = wide(title);
    let dir_w = wide(&start_dir.to_string_lossy());
    let ext_w = def_ext.map(wide);
    let flags = if save {
        OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY
    } else {
        OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY
    };
    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: owner_hwnd(),
        h_instance: ptr::null_mut(),
        lpstr_filter: filter_w.as_ptr(),
        lpstr_custom_filter: ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: dir_w.as_ptr(),
        lpstr_title: title_w.as_ptr(),
        flags,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: ext_w.as_ref().map(|v| v.as_ptr()).unwrap_or(ptr::null()),
        l_cust_data: 0,
        lpfn_hook: ptr::null_mut(),
        lp_template_name: ptr::null(),
        pv_reserved: ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };
    let ok = unsafe {
        if save {
            GetSaveFileNameW(&mut ofn)
        } else {
            GetOpenFileNameW(&mut ofn)
        }
    };
    if ok == 0 {
        return None;
    }
    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(0);
    if len == 0 {
        return None;
    }
    let os = OsString::from_wide(&file_buf[..len]);
    Some((PathBuf::from(os), ofn.n_filter_index))
}

pub fn open_file(start_dir: &Path) -> Option<PathBuf> {
    run_dialog(false, "Open model", start_dir, None, None, MODEL_FILTER).map(|(path, _)| path)
}

pub fn save_file(start_dir: &Path, initial_name: &str, title: &str) -> Option<PathBuf> {
    let name = Path::new(initial_name);
    let initial = if name.is_absolute() {
        initial_name.to_string()
    } else {
        start_dir.join(name).to_string_lossy().into_owned()
    };
    run_dialog(
        true,
        title,
        start_dir,
        Some(&initial),
        Some("qmodel"),
        MODEL_FILTER,
    )
    .map(|(path, _)| path)
}

/// Native Save dialog for a new empty model. Filter index 1 = qmodel,
/// 2 = umodel; the caller normalizes the returned file name/suffix.
pub fn new_model_file(start_dir: &Path) -> Option<(PathBuf, u32)> {
    let initial = start_dir.join("new_model").to_string_lossy().into_owned();
    run_dialog(
        true,
        "New model",
        start_dir,
        Some(&initial),
        None,
        NEW_MODEL_FILTER,
    )
}
