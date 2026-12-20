//! `pob-host <pob-dir> <script.lua> [args...]`
//!
//! Loads `<pob-dir>/runtime/lua51.dll` (the LuaJIT build Path of Building ships), opens the standard
//! libraries, points `package.path`/`package.cpath` at PoB's runtime folder, changes directory to
//! `<pob-dir>/src` (PoB resolves its files relative to it) and runs the script with the remaining
//! arguments in the global `arg` table. Exit code 1 and the Lua error on stderr if it fails.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;

type State = *mut c_void;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: pob-host <pob-dir> <script.lua> [args...]");
        std::process::exit(2);
    }
    let pob = std::fs::canonicalize(&args[1]).expect("PoB dir not found");
    let script = std::fs::canonicalize(&args[2]).expect("script not found");
    let runtime = pob.join("runtime");
    let caller_cwd = std::env::current_dir().expect("no current dir");
    // PoB's native modules (lua-utf8.dll, zlib1.dll) sit next to lua51.dll.
    let path = std::env::var("PATH").unwrap_or_default();
    // SAFETY: single-threaded, before any other thread exists.
    unsafe { std::env::set_var("PATH", format!("{};{}", runtime.display(), path)) };
    std::env::set_current_dir(pob.join("src")).expect("cannot enter PoB src dir");

    // SAFETY: plain C API of LuaJIT 2.1; signatures as in lua.h/lauxlib.h.
    unsafe {
        let lib =
            libloading::Library::new(runtime.join("lua51.dll")).expect("cannot load lua51.dll");
        let newstate: libloading::Symbol<unsafe extern "C" fn() -> State> =
            lib.get(b"luaL_newstate").unwrap();
        let openlibs: libloading::Symbol<unsafe extern "C" fn(State)> =
            lib.get(b"luaL_openlibs").unwrap();
        let loadbuffer: libloading::Symbol<
            unsafe extern "C" fn(State, *const c_char, usize, *const c_char) -> c_int,
        > = lib.get(b"luaL_loadbuffer").unwrap();
        let pcall: libloading::Symbol<unsafe extern "C" fn(State, c_int, c_int, c_int) -> c_int> =
            lib.get(b"lua_pcall").unwrap();
        let tolstring: libloading::Symbol<
            unsafe extern "C" fn(State, c_int, *mut usize) -> *const c_char,
        > = lib.get(b"lua_tolstring").unwrap();

        let l = newstate();
        openlibs(l);
        let rt = lua_str(&runtime);
        let mut boot = format!(
            "package.path = '{rt}/lua/?.lua;{rt}/lua/?/init.lua;' .. package.path\n\
             package.cpath = '{rt}/?.dll;' .. package.cpath\n\
             POB_RUNTIME = '{rt}'\nPOB_CALLER_CWD = '{}'\narg = {{ [0] = '{}'",
            lua_str(&caller_cwd),
            lua_str(&script)
        );
        for a in &args[3..] {
            boot.push_str(&format!(
                ", '{}'",
                a.replace('\\', "\\\\").replace('\'', "\\'")
            ));
        }
        boot.push_str(&format!(" }}\nreturn dofile('{}')\n", lua_str(&script)));

        let name = CString::new("=pob-host").unwrap();
        let mut rc = loadbuffer(l, boot.as_ptr().cast(), boot.len(), name.as_ptr());
        if rc == 0 {
            rc = pcall(l, 0, 0, 0);
        }
        if rc != 0 {
            let msg = tolstring(l, -1, std::ptr::null_mut());
            let msg = if msg.is_null() {
                "(no message)".into()
            } else {
                CStr::from_ptr(msg).to_string_lossy()
            };
            eprintln!("lua error: {msg}");
            std::process::exit(1);
        }
        // Leak the library: PoB's state may hold pointers into it until exit.
        std::mem::forget(lib);
    }
}

fn lua_str(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\")
        .unwrap_or(&s)
        .replace('\\', "/")
        .replace('\'', "\\'")
}
