// native external drag-and-drop bridge so songs and playlists can be dragged out into Discord, browsers, or editors like files
//
// On Windows, winit 0.30.13 panics if WM_PAINT re-enters `call_event_handler` while `event_handler` is taken.
// Therefore `schedule_text_drag` NEVER runs OLE `DoDragDrop` synchronously inside `window_event`; it posts
// `WM_APP_START_DRAG` to a message-only helper window so the modal OLE drag loop executes at top level.

use std::sync::mpsc::Sender;
use std::sync::Arc;

pub(crate) const NATIVE_EXTERNAL_DRAG: bool = cfg!(windows);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ExternalDragOutcome {
    #[cfg(windows)]
    Dropped,
    #[cfg(windows)]
    Cancelled,
    FallbackCopy,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ExternalDragPayload {
    pub text: String,
    pub url: Option<String>,
    pub is_playlist: bool,
    pub is_batch: bool,
}

pub(crate) fn schedule_text_drag(
    payload: ExternalDragPayload,
    tx: Sender<(ExternalDragPayload, ExternalDragOutcome)>,
    wake: Arc<dyn Fn() + Send + Sync>,
) {
    #[cfg(windows)]
    {
        win::schedule(payload, tx, wake);
    }
    #[cfg(not(windows))]
    {
        let _ = tx.send((payload, ExternalDragOutcome::FallbackCopy));
        wake();
    }
}

#[cfg(any(windows, test))]
mod ole {
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::sync::Arc;

    pub type HResult = i32;
    pub const S_OK: HResult = 0;
    pub const S_FALSE: HResult = 1;
    pub const E_NOTIMPL: HResult = 0x8000_4001u32 as i32;
    pub const E_NOINTERFACE: HResult = 0x8000_4002u32 as i32;
    pub const E_POINTER: HResult = 0x8000_4003u32 as i32;
    pub const E_INVALIDARG: HResult = 0x8007_0057u32 as i32;
    pub const E_OUTOFMEMORY: HResult = 0x8007_000Eu32 as i32;
    pub const DV_E_FORMATETC: HResult = 0x8004_0064u32 as i32;
    pub const OLE_E_ADVISENOTSUPPORTED: HResult = 0x8004_0003u32 as i32;
    pub const DATA_S_SAMEFORMATETC: HResult = 0x0004_0130u32 as i32;
    pub const DRAGDROP_S_DROP: HResult = 0x0004_0100u32 as i32;
    pub const DRAGDROP_S_CANCEL: HResult = 0x0004_0101u32 as i32;
    pub const DRAGDROP_S_USEDEFAULTCURSORS: HResult = 0x0004_0102u32 as i32;

    pub const CF_TEXT: u16 = 1;
    pub const CF_UNICODETEXT: u16 = 13;
    pub const DVASPECT_CONTENT: u32 = 1;
    pub const TYMED_HGLOBAL: u32 = 1;
    pub const DATADIR_GET: u32 = 1;
    #[cfg(windows)]
    pub const DROPEFFECT_NONE: u32 = 0;
    pub const DROPEFFECT_COPY: u32 = 1;
    #[cfg(windows)]
    pub const DROPEFFECT_LINK: u32 = 4;
    pub const MK_LBUTTON: u32 = 0x0001;
    pub const MK_RBUTTON: u32 = 0x0002;

    pub type HGlobalAllocFn = unsafe fn(&[u8]) -> *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Guid {
        pub data1: u32,
        pub data2: u16,
        pub data3: u16,
        pub data4: [u8; 8],
    }

    pub const IID_IUNKNOWN: Guid = Guid {
        data1: 0x0000_0000,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    pub const IID_IDROPSOURCE: Guid = Guid {
        data1: 0x0000_0121,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    pub const IID_IDATAOBJECT: Guid = Guid {
        data1: 0x0000_010E,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };
    pub const IID_IENUMFORMATETC: Guid = Guid {
        data1: 0x0000_0103,
        data2: 0x0000,
        data3: 0x0000,
        data4: [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46],
    };

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct FormatEtc {
        pub cf_format: u16,
        pub ptd: *mut c_void,
        pub dw_aspect: u32,
        pub lindex: i32,
        pub tymed: u32,
    }

    impl FormatEtc {
        pub fn hglobal(cf_format: u16) -> Self {
            Self {
                cf_format,
                ptd: ptr::null_mut(),
                dw_aspect: DVASPECT_CONTENT,
                lindex: -1,
                tymed: TYMED_HGLOBAL,
            }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct StgMedium {
        pub tymed: u32,
        pub hglobal: *mut c_void,
        pub p_unk_for_release: *mut c_void,
    }

    // ---- IDropSource ----

    #[repr(C)]
    pub struct IDropSourceVtbl {
        pub query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HResult,
        pub add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub query_continue_drag: unsafe extern "system" fn(*mut c_void, i32, u32) -> HResult,
        pub give_feedback: unsafe extern "system" fn(*mut c_void, u32) -> HResult,
    }

    #[repr(C)]
    pub struct DropSource {
        pub vtbl: *const IDropSourceVtbl,
        refs: AtomicU32,
        escaped: Arc<AtomicBool>,
    }

    static DROP_SOURCE_VTBL: IDropSourceVtbl = IDropSourceVtbl {
        query_interface: ds_query_interface,
        add_ref: ds_add_ref,
        release: ds_release,
        query_continue_drag: ds_query_continue_drag,
        give_feedback: ds_give_feedback,
    };

    impl DropSource {
        pub fn new(escaped: Arc<AtomicBool>) -> *mut DropSource {
            Box::into_raw(Box::new(Self {
                vtbl: &DROP_SOURCE_VTBL,
                refs: AtomicU32::new(1),
                escaped,
            }))
        }
    }

    unsafe extern "system" fn ds_query_interface(this: *mut c_void, riid: *const Guid, ppv: *mut *mut c_void) -> HResult {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        *ppv = ptr::null_mut();
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == IID_IDROPSOURCE {
            *ppv = this;
            ds_add_ref(this);
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn ds_add_ref(this: *mut c_void) -> u32 {
        (*(this as *mut DropSource)).refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn ds_release(this: *mut c_void) -> u32 {
        let prev = (*(this as *mut DropSource)).refs.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut DropSource));
        }
        prev - 1
    }

    unsafe extern "system" fn ds_query_continue_drag(this: *mut c_void, f_escape_pressed: i32, grf_key_state: u32) -> HResult {
        let obj = &*(this as *mut DropSource);
        if f_escape_pressed != 0 || (grf_key_state & MK_RBUTTON) != 0 {
            obj.escaped.store(true, Ordering::Release);
            DRAGDROP_S_CANCEL
        } else if (grf_key_state & MK_LBUTTON) == 0 {
            DRAGDROP_S_DROP
        } else {
            S_OK
        }
    }

    unsafe extern "system" fn ds_give_feedback(_this: *mut c_void, _dw_effect: u32) -> HResult {
        DRAGDROP_S_USEDEFAULTCURSORS
    }

    // ---- IEnumFORMATETC ----

    #[repr(C)]
    pub struct IEnumFormatEtcVtbl {
        pub query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HResult,
        pub add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub next: unsafe extern "system" fn(*mut c_void, u32, *mut FormatEtc, *mut u32) -> HResult,
        pub skip: unsafe extern "system" fn(*mut c_void, u32) -> HResult,
        pub reset: unsafe extern "system" fn(*mut c_void) -> HResult,
        pub clone: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HResult,
    }

    #[repr(C)]
    pub struct FormatEtcEnum {
        pub vtbl: *const IEnumFormatEtcVtbl,
        refs: AtomicU32,
        formats: Vec<FormatEtc>,
        index: AtomicU32,
    }

    static ENUM_VTBL: IEnumFormatEtcVtbl = IEnumFormatEtcVtbl {
        query_interface: enum_query_interface,
        add_ref: enum_add_ref,
        release: enum_release,
        next: enum_next,
        skip: enum_skip,
        reset: enum_reset,
        clone: enum_clone,
    };

    impl FormatEtcEnum {
        pub fn new(formats: Vec<FormatEtc>, index: u32) -> *mut FormatEtcEnum {
            Box::into_raw(Box::new(Self {
                vtbl: &ENUM_VTBL,
                refs: AtomicU32::new(1),
                formats,
                index: AtomicU32::new(index),
            }))
        }
    }

    unsafe extern "system" fn enum_query_interface(this: *mut c_void, riid: *const Guid, ppv: *mut *mut c_void) -> HResult {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        *ppv = ptr::null_mut();
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == IID_IENUMFORMATETC {
            *ppv = this;
            enum_add_ref(this);
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn enum_add_ref(this: *mut c_void) -> u32 {
        (*(this as *mut FormatEtcEnum)).refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn enum_release(this: *mut c_void) -> u32 {
        let prev = (*(this as *mut FormatEtcEnum)).refs.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut FormatEtcEnum));
        }
        prev - 1
    }

    unsafe extern "system" fn enum_next(this: *mut c_void, celt: u32, rgelt: *mut FormatEtc, fetched: *mut u32) -> HResult {
        if rgelt.is_null() {
            return E_POINTER;
        }
        if celt > 1 && fetched.is_null() {
            return E_INVALIDARG;
        }
        let obj = &*(this as *mut FormatEtcEnum);
        let cur = obj.index.load(Ordering::Relaxed) as usize;
        let remain = obj.formats.len().saturating_sub(cur);
        let take = remain.min(celt as usize);
        for i in 0..take {
            ptr::write(rgelt.add(i), obj.formats[cur + i]);
        }
        obj.index.store((cur + take) as u32, Ordering::Relaxed);
        if !fetched.is_null() {
            *fetched = take as u32;
        }
        if take == celt as usize { S_OK } else { S_FALSE }
    }

    unsafe extern "system" fn enum_skip(this: *mut c_void, celt: u32) -> HResult {
        let obj = &*(this as *mut FormatEtcEnum);
        let cur = obj.index.load(Ordering::Relaxed) as usize;
        let next = cur.saturating_add(celt as usize);
        if next <= obj.formats.len() {
            obj.index.store(next as u32, Ordering::Relaxed);
            S_OK
        } else {
            obj.index.store(obj.formats.len() as u32, Ordering::Relaxed);
            S_FALSE
        }
    }

    unsafe extern "system" fn enum_reset(this: *mut c_void) -> HResult {
        (*(this as *mut FormatEtcEnum)).index.store(0, Ordering::Relaxed);
        S_OK
    }

    unsafe extern "system" fn enum_clone(this: *mut c_void, out: *mut *mut c_void) -> HResult {
        if out.is_null() {
            return E_POINTER;
        }
        let obj = &*(this as *mut FormatEtcEnum);
        let cloned = FormatEtcEnum::new(obj.formats.clone(), obj.index.load(Ordering::Relaxed));
        *out = cloned as *mut c_void;
        S_OK
    }

    // ---- IDataObject ----

    #[repr(C)]
    pub struct IDataObjectVtbl {
        pub query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HResult,
        pub add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        pub release: unsafe extern "system" fn(*mut c_void) -> u32,
        pub get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> HResult,
        pub get_data_here: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut StgMedium) -> HResult,
        pub query_get_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc) -> HResult,
        pub get_canonical_format_etc: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *mut FormatEtc) -> HResult,
        pub set_data: unsafe extern "system" fn(*mut c_void, *const FormatEtc, *const StgMedium, i32) -> HResult,
        pub enum_format_etc: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> HResult,
        pub d_advise: unsafe extern "system" fn(*mut c_void, *const FormatEtc, u32, *mut c_void, *mut u32) -> HResult,
        pub d_unadvise: unsafe extern "system" fn(*mut c_void, u32) -> HResult,
        pub enum_d_advise: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HResult,
    }

    #[derive(Clone)]
    struct FormatPayload {
        fmt: FormatEtc,
        bytes: Vec<u8>,
    }

    #[repr(C)]
    pub struct TextDataObject {
        pub vtbl: *const IDataObjectVtbl,
        refs: AtomicU32,
        entries: Vec<FormatPayload>,
        alloc_hglobal: HGlobalAllocFn,
    }

    static DATA_OBJ_VTBL: IDataObjectVtbl = IDataObjectVtbl {
        query_interface: do_query_interface,
        add_ref: do_add_ref,
        release: do_release,
        get_data: do_get_data,
        get_data_here: do_get_data_here,
        query_get_data: do_query_get_data,
        get_canonical_format_etc: do_get_canonical_format_etc,
        set_data: do_set_data,
        enum_format_etc: do_enum_format_etc,
        d_advise: do_d_advise,
        d_unadvise: do_d_unadvise,
        enum_d_advise: do_enum_d_advise,
    };

    fn utf16_nul(text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity((text.len() + 1) * 2);
        for unit in text.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn utf8_nul(text: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(text.len() + 1);
        out.extend_from_slice(text.as_bytes());
        out.push(0);
        out
    }

    impl TextDataObject {
        pub fn new(
            text: &str,
            url: Option<&str>,
            cf_url_w: u16,
            cf_url_a: u16,
            alloc_hglobal: HGlobalAllocFn,
        ) -> *mut TextDataObject {
            let mut entries = vec![
                FormatPayload { fmt: FormatEtc::hglobal(CF_UNICODETEXT), bytes: utf16_nul(text) },
                FormatPayload { fmt: FormatEtc::hglobal(CF_TEXT), bytes: utf8_nul(text) },
            ];
            if let Some(u) = url {
                if cf_url_w != 0 {
                    entries.push(FormatPayload { fmt: FormatEtc::hglobal(cf_url_w), bytes: utf16_nul(u) });
                }
                if cf_url_a != 0 {
                    entries.push(FormatPayload { fmt: FormatEtc::hglobal(cf_url_a), bytes: utf8_nul(u) });
                }
            }
            Box::into_raw(Box::new(Self {
                vtbl: &DATA_OBJ_VTBL,
                refs: AtomicU32::new(1),
                entries,
                alloc_hglobal,
            }))
        }

        fn find(&self, req: &FormatEtc) -> Option<&FormatPayload> {
            if (req.dw_aspect & DVASPECT_CONTENT) == 0 || (req.tymed & TYMED_HGLOBAL) == 0 {
                return None;
            }
            self.entries.iter().find(|e| e.fmt.cf_format == req.cf_format)
        }
    }

    unsafe extern "system" fn do_query_interface(this: *mut c_void, riid: *const Guid, ppv: *mut *mut c_void) -> HResult {
        if ppv.is_null() || riid.is_null() {
            return E_POINTER;
        }
        *ppv = ptr::null_mut();
        let iid = *riid;
        if iid == IID_IUNKNOWN || iid == IID_IDATAOBJECT {
            *ppv = this;
            do_add_ref(this);
            S_OK
        } else {
            E_NOINTERFACE
        }
    }

    unsafe extern "system" fn do_add_ref(this: *mut c_void) -> u32 {
        (*(this as *mut TextDataObject)).refs.fetch_add(1, Ordering::Relaxed) + 1
    }

    unsafe extern "system" fn do_release(this: *mut c_void) -> u32 {
        let prev = (*(this as *mut TextDataObject)).refs.fetch_sub(1, Ordering::Release);
        if prev == 1 {
            std::sync::atomic::fence(Ordering::Acquire);
            drop(Box::from_raw(this as *mut TextDataObject));
        }
        prev - 1
    }

    unsafe extern "system" fn do_get_data(this: *mut c_void, req: *const FormatEtc, out: *mut StgMedium) -> HResult {
        if req.is_null() || out.is_null() {
            return E_POINTER;
        }
        *out = StgMedium { tymed: 0, hglobal: ptr::null_mut(), p_unk_for_release: ptr::null_mut() };
        let obj = &*(this as *mut TextDataObject);
        let Some(entry) = obj.find(&*req) else {
            return DV_E_FORMATETC;
        };
        let handle = (obj.alloc_hglobal)(&entry.bytes);
        if handle.is_null() {
            return E_OUTOFMEMORY;
        }
        *out = StgMedium {
            tymed: TYMED_HGLOBAL,
            hglobal: handle,
            p_unk_for_release: ptr::null_mut(),
        };
        S_OK
    }

    unsafe extern "system" fn do_get_data_here(_this: *mut c_void, _req: *const FormatEtc, _out: *mut StgMedium) -> HResult {
        E_NOTIMPL
    }

    unsafe extern "system" fn do_query_get_data(this: *mut c_void, req: *const FormatEtc) -> HResult {
        if req.is_null() {
            return E_INVALIDARG;
        }
        let obj = &*(this as *mut TextDataObject);
        if obj.find(&*req).is_some() { S_OK } else { DV_E_FORMATETC }
    }

    unsafe extern "system" fn do_get_canonical_format_etc(_this: *mut c_void, _inp: *const FormatEtc, out: *mut FormatEtc) -> HResult {
        if !out.is_null() {
            (*out).ptd = ptr::null_mut();
        }
        DATA_S_SAMEFORMATETC
    }

    unsafe extern "system" fn do_set_data(_this: *mut c_void, _req: *const FormatEtc, _med: *const StgMedium, _release: i32) -> HResult {
        E_NOTIMPL
    }

    unsafe extern "system" fn do_enum_format_etc(this: *mut c_void, dir: u32, out: *mut *mut c_void) -> HResult {
        if out.is_null() {
            return E_POINTER;
        }
        *out = ptr::null_mut();
        if dir != DATADIR_GET {
            return E_NOTIMPL;
        }
        let obj = &*(this as *mut TextDataObject);
        let formats = obj.entries.iter().map(|e| e.fmt).collect();
        *out = FormatEtcEnum::new(formats, 0) as *mut c_void;
        S_OK
    }

    unsafe extern "system" fn do_d_advise(_this: *mut c_void, _fmt: *const FormatEtc, _advf: u32, _sink: *mut c_void, _conn: *mut u32) -> HResult {
        OLE_E_ADVISENOTSUPPORTED
    }

    unsafe extern "system" fn do_d_unadvise(_this: *mut c_void, _conn: u32) -> HResult {
        OLE_E_ADVISENOTSUPPORTED
    }

    unsafe extern "system" fn do_enum_d_advise(_this: *mut c_void, out: *mut *mut c_void) -> HResult {
        if !out.is_null() {
            *out = ptr::null_mut();
        }
        OLE_E_ADVISENOTSUPPORTED
    }
}

#[cfg(windows)]
mod win {
    use super::ole::{
        self, DropSource, TextDataObject, DRAGDROP_S_DROP, DROPEFFECT_COPY, DROPEFFECT_LINK,
        DROPEFFECT_NONE, S_FALSE, S_OK,
    };
    use super::{ExternalDragOutcome, ExternalDragPayload};
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::Sender;
    use std::sync::{Arc, Mutex};

    const WM_APP_START_DRAG: u32 = 0x8000 + 0x42;
    const GHND: u32 = 0x0042;
    const VK_LBUTTON: i32 = 0x01;
    const HWND_MESSAGE: *mut c_void = (-3isize) as *mut c_void;

    type WndProc = Option<unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize>;

    #[repr(C)]
    struct WndClassW {
        style: u32,
        lpfn_wnd_proc: WndProc,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: *mut c_void,
        h_icon: *mut c_void,
        h_cursor: *mut c_void,
        hbr_background: *mut c_void,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
    }

    #[link(name = "ole32")]
    extern "system" {
        fn OleInitialize(pv_reserved: *mut c_void) -> i32;
        fn OleUninitialize();
        fn DoDragDrop(
            p_data_obj: *mut c_void,
            p_drop_source: *mut c_void,
            dw_ok_effects: u32,
            pdw_effect: *mut u32,
        ) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn ReleaseCapture() -> i32;
        fn RegisterClipboardFormatW(lpsz_format: *const u16) -> u32;
        fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: *mut c_void,
            h_menu: *mut c_void,
            h_instance: *mut c_void,
            lp_param: *mut c_void,
        ) -> *mut c_void;
        fn DefWindowProcW(h_wnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn PostMessageW(h_wnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn GetAsyncKeyState(v_key: i32) -> i16;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> *mut c_void;
        fn GlobalAlloc(u_flags: u32, dw_bytes: usize) -> *mut c_void;
        fn GlobalLock(h_mem: *mut c_void) -> *mut c_void;
        fn GlobalUnlock(h_mem: *mut c_void) -> i32;
        fn GlobalFree(h_mem: *mut c_void) -> *mut c_void;
    }

    struct DragJob {
        payload: ExternalDragPayload,
        tx: Sender<(ExternalDragPayload, ExternalDragOutcome)>,
        wake: Arc<dyn Fn() + Send + Sync>,
    }

    static PENDING: Mutex<Option<DragJob>> = Mutex::new(None);
    static HELPER_HWND: Mutex<usize> = Mutex::new(0);

    fn wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn alloc_hglobal(bytes: &[u8]) -> *mut c_void {
        let handle = GlobalAlloc(GHND, bytes.len());
        if handle.is_null() {
            return ptr::null_mut();
        }
        let dst = GlobalLock(handle) as *mut u8;
        if dst.is_null() {
            let _ = GlobalFree(handle);
            return ptr::null_mut();
        }
        ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
        let _ = GlobalUnlock(handle);
        handle
    }

    fn ensure_helper_hwnd() -> *mut c_void {
        let Ok(mut slot) = HELPER_HWND.lock() else {
            return ptr::null_mut();
        };
        if *slot != 0 {
            return *slot as *mut c_void;
        }
        let class_name = wide_nul("NatkiOleDragHelper");
        let empty = wide_nul("");
        unsafe {
            let hinst = GetModuleHandleW(ptr::null());
            let wc = WndClassW {
                style: 0,
                lpfn_wnd_proc: Some(helper_wndproc),
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinst,
                h_icon: ptr::null_mut(),
                h_cursor: ptr::null_mut(),
                hbr_background: ptr::null_mut(),
                lpsz_menu_name: ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                empty.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                hinst,
                ptr::null_mut(),
            );
            if !hwnd.is_null() {
                *slot = hwnd as usize;
            }
            hwnd
        }
    }

    unsafe extern "system" fn helper_wndproc(hwnd: *mut c_void, msg: u32, w_param: usize, l_param: isize) -> isize {
        if msg == WM_APP_START_DRAG {
            let job = PENDING.lock().ok().and_then(|mut g| g.take());
            if let Some(job) = job {
                let outcome = run_ole_drag(&job.payload);
                let _ = job.tx.send((job.payload, outcome));
                (job.wake)();
            }
            return 0;
        }
        DefWindowProcW(hwnd, msg, w_param, l_param)
    }

    unsafe fn run_ole_drag(payload: &ExternalDragPayload) -> ExternalDragOutcome {
        // if the user already let go before DispatchMessageW picked up WM_APP_START_DRAG, copy to clipboard cleanly
        if (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) == 0 {
            return ExternalDragOutcome::FallbackCopy;
        }
        let _ = ReleaseCapture();
        let init = OleInitialize(ptr::null_mut());
        if init != S_OK && init != S_FALSE {
            return ExternalDragOutcome::FallbackCopy;
        }
        let cf_url_w = RegisterClipboardFormatW(wide_nul("UniformResourceLocatorW").as_ptr()) as u16;
        let cf_url_a = RegisterClipboardFormatW(wide_nul("UniformResourceLocator").as_ptr()) as u16;
        let escaped = Arc::new(AtomicBool::new(false));
        let data_obj = TextDataObject::new(
            &payload.text,
            payload.url.as_deref(),
            cf_url_w,
            cf_url_a,
            alloc_hglobal,
        );
        let drop_src = DropSource::new(escaped.clone());
        let mut effect = DROPEFFECT_NONE;
        let hr = DoDragDrop(
            data_obj as *mut c_void,
            drop_src as *mut c_void,
            DROPEFFECT_COPY | DROPEFFECT_LINK,
            &mut effect,
        );
        let data_vtbl = &*(*data_obj).vtbl;
        let src_vtbl = &*(*drop_src).vtbl;
        (data_vtbl.release)(data_obj as *mut c_void);
        (src_vtbl.release)(drop_src as *mut c_void);
        OleUninitialize();

        if hr == DRAGDROP_S_DROP && effect != DROPEFFECT_NONE {
            ExternalDragOutcome::Dropped
        } else if escaped.load(Ordering::Acquire) {
            ExternalDragOutcome::Cancelled
        } else {
            ExternalDragOutcome::FallbackCopy
        }
    }

    pub(super) fn schedule(
        payload: ExternalDragPayload,
        tx: Sender<(ExternalDragPayload, ExternalDragOutcome)>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) {
        let hwnd = ensure_helper_hwnd();
        if hwnd.is_null() {
            let _ = tx.send((payload, ExternalDragOutcome::FallbackCopy));
            wake();
            return;
        }
        if let Ok(mut slot) = PENDING.lock() {
            *slot = Some(DragJob { payload, tx, wake });
        }
        unsafe {
            if PostMessageW(hwnd, WM_APP_START_DRAG, 0, 0) == 0 {
                if let Some(job) = PENDING.lock().ok().and_then(|mut g| g.take()) {
                    let _ = job.tx.send((job.payload, ExternalDragOutcome::FallbackCopy));
                    (job.wake)();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ole::*;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    unsafe fn test_alloc(bytes: &[u8]) -> *mut c_void {
        let boxed = Box::new(bytes.to_vec());
        Box::into_raw(boxed) as *mut c_void
    }

    unsafe fn take_test_bytes(handle: *mut c_void) -> Vec<u8> {
        *Box::from_raw(handle as *mut Vec<u8>)
    }

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn com_struct_layouts_match_win64_abi() {
        assert_eq!(std::mem::size_of::<FormatEtc>(), 32);
        assert_eq!(std::mem::size_of::<StgMedium>(), 24);
    }

    #[test]
    fn drop_source_tracks_refcount_escape_and_release() {
        let escaped = Arc::new(AtomicBool::new(false));
        let src = DropSource::new(escaped.clone());
        unsafe {
            let vtbl = &*(*src).vtbl;
            let mut out: *mut c_void = ptr::null_mut();
            assert_eq!((vtbl.query_interface)(src as *mut c_void, &IID_IDROPSOURCE, &mut out), S_OK);
            assert_eq!(out, src as *mut c_void);
            assert_eq!((vtbl.query_continue_drag)(src as *mut c_void, 0, MK_LBUTTON), S_OK);
            assert_eq!((vtbl.query_continue_drag)(src as *mut c_void, 0, 0), DRAGDROP_S_DROP);
            assert!(!escaped.load(Ordering::Acquire));
            assert_eq!((vtbl.query_continue_drag)(src as *mut c_void, 1, MK_LBUTTON), DRAGDROP_S_CANCEL);
            assert!(escaped.load(Ordering::Acquire));
            assert_eq!((vtbl.give_feedback)(src as *mut c_void, DROPEFFECT_COPY), DRAGDROP_S_USEDEFAULTCURSORS);
            assert_eq!((vtbl.release)(src as *mut c_void), 1);
            assert_eq!((vtbl.release)(src as *mut c_void), 0);
        }
    }

    #[test]
    fn data_object_serves_text_url_and_enumerates_formats() {
        let url = "https://music.youtube.com/watch?v=abc123";
        let obj = TextDataObject::new(url, Some(url), 49160, 49161, test_alloc);
        unsafe {
            let vtbl = &*(*obj).vtbl;
            let req_w = FormatEtc::hglobal(CF_UNICODETEXT);
            let req_a = FormatEtc::hglobal(CF_TEXT);
            let req_url = FormatEtc::hglobal(49160);
            let req_bad = FormatEtc::hglobal(999);

            assert_eq!((vtbl.query_get_data)(obj as *mut c_void, &req_w), S_OK);
            assert_eq!((vtbl.query_get_data)(obj as *mut c_void, &req_url), S_OK);
            assert_eq!((vtbl.query_get_data)(obj as *mut c_void, &req_bad), DV_E_FORMATETC);

            let mut med = StgMedium { tymed: 0, hglobal: ptr::null_mut(), p_unk_for_release: ptr::null_mut() };
            assert_eq!((vtbl.get_data)(obj as *mut c_void, &req_w, &mut med), S_OK);
            assert_eq!(med.tymed, TYMED_HGLOBAL);
            let bytes = take_test_bytes(med.hglobal);
            let u16s: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            assert_eq!(*u16s.last().unwrap(), 0);
            assert_eq!(String::from_utf16(&u16s[..u16s.len() - 1]).unwrap(), url);

            assert_eq!((vtbl.get_data)(obj as *mut c_void, &req_a, &mut med), S_OK);
            let ascii = take_test_bytes(med.hglobal);
            assert_eq!(ascii.last().copied(), Some(0));
            assert_eq!(std::str::from_utf8(&ascii[..ascii.len() - 1]).unwrap(), url);

            let mut en: *mut c_void = ptr::null_mut();
            assert_eq!((vtbl.enum_format_etc)(obj as *mut c_void, DATADIR_GET, &mut en), S_OK);
            let e_vtbl = &*(*(en as *mut FormatEtcEnum)).vtbl;
            let mut list = [FormatEtc::hglobal(0); 5];
            let mut got = 0u32;
            assert_eq!((e_vtbl.next)(en, 5, list.as_mut_ptr(), &mut got), S_FALSE);
            assert_eq!(got, 4);
            assert_eq!((e_vtbl.reset)(en), S_OK);
            assert_eq!((e_vtbl.skip)(en, 2), S_OK);
            let mut cloned: *mut c_void = ptr::null_mut();
            assert_eq!((e_vtbl.clone)(en, &mut cloned), S_OK);
            assert_eq!((e_vtbl.release)(cloned), 0);
            assert_eq!((e_vtbl.release)(en), 0);
            assert_eq!((vtbl.release)(obj as *mut c_void), 0);
        }
    }
}
