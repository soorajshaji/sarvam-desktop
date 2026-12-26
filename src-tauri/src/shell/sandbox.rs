//! Sandboxed commands on Windows: the process runs at Low integrity.
//!
//! Windows blocks Low-integrity processes from writing to anything labelled
//! Medium or higher, which is almost every file and registry key the user
//! owns. They can still read. The chat's scratch folder is labelled Low, so
//! scripts can write there and nowhere else. This is the mechanism browsers
//! use for sandboxed tabs ("Protected Mode").
//!
//! The network is not blocked.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;

use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT, WAIT_OBJECT_0};
use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows_sys::Win32::Security::{
    DuplicateTokenEx, GetLengthSid, SecurityImpersonation, SetTokenInformation, TokenIntegrityLevel, TokenPrimary,
    PSID, SECURITY_ATTRIBUTES, SID_AND_ATTRIBUTES, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_MANDATORY_LABEL, TOKEN_QUERY,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessAsUserW, GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, ResumeThread, WaitForSingleObject,
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, INFINITE, PROCESS_INFORMATION,
    STARTF_USESTDHANDLES, STARTUPINFOW,
};

/// `SE_GROUP_INTEGRITY` (in a feature module we don't otherwise need).
const SE_GROUP_INTEGRITY: u32 = 0x20;
/// Low mandatory level.
const LOW_INTEGRITY_SID: &str = "S-1-16-4096";

fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn check(ok: i32, what: &str) -> io::Result<()> {
    if ok == 0 {
        let e = io::Error::last_os_error();
        Err(io::Error::new(e.kind(), format!("{what}: {e}")))
    } else {
        Ok(())
    }
}

/// Closes a handle on drop.
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// A running sandboxed process inside a kill-on-close job.
pub struct LowChild {
    process: Owned,
    job: Owned,
    pub stdout: Option<File>,
    pub stderr: Option<File>,
}

// The handles are plain kernel handles, usable from any thread.
unsafe impl Send for LowChild {}
unsafe impl Sync for LowChild {}

impl LowChild {
    /// Kill the process and everything it started.
    pub fn kill(&self) {
        unsafe { TerminateJobObject(self.job.0, 1) };
    }

    /// Block until the process exits; returns its exit code.
    pub fn wait(&self) -> Option<i32> {
        unsafe {
            if WaitForSingleObject(self.process.0, INFINITE) != WAIT_OBJECT_0 {
                return None;
            }
            let mut code = 0u32;
            (GetExitCodeProcess(self.process.0, &mut code) != 0).then_some(code as i32)
        }
    }
}

/// Windows command-line quoting for one argument.
pub fn quote(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                out.push(c);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

fn env_block(env: &[(OsString, OsString)]) -> Vec<u16> {
    let mut vars: Vec<&(OsString, OsString)> = env.iter().collect();
    // CreateProcess expects the block sorted by name, ignoring case.
    vars.sort_by_key(|(k, _)| k.to_string_lossy().to_uppercase());
    let mut block = Vec::new();
    for (k, v) in vars {
        block.extend(k.encode_wide());
        block.push(b'=' as u16);
        block.extend(v.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// Inheritable pipe; returns (parent end, child end). `read_by_parent`
/// says which end the parent keeps.
fn pipe(read_by_parent: bool) -> io::Result<(Owned, Owned)> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: 1,
    };
    let (mut r, mut w): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
    check(unsafe { CreatePipe(&mut r, &mut w, &sa, 0) }, "CreatePipe")?;
    let (parent, child) = if read_by_parent { (Owned(r), Owned(w)) } else { (Owned(w), Owned(r)) };
    check(unsafe { SetHandleInformation(parent.0, HANDLE_FLAG_INHERIT, 0) }, "SetHandleInformation")?;
    Ok((parent, child))
}

/// A copy of this process's token lowered to Low integrity.
fn low_token() -> io::Result<Owned> {
    unsafe {
        let mut own: HANDLE = std::ptr::null_mut();
        check(
            OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ASSIGN_PRIMARY, &mut own),
            "OpenProcessToken",
        )?;
        let own = Owned(own);
        let mut dup: HANDLE = std::ptr::null_mut();
        check(
            DuplicateTokenEx(
                own.0,
                TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ADJUST_DEFAULT | TOKEN_ASSIGN_PRIMARY,
                std::ptr::null(),
                SecurityImpersonation,
                TokenPrimary,
                &mut dup,
            ),
            "DuplicateTokenEx",
        )?;
        let dup = Owned(dup);
        let mut sid: PSID = std::ptr::null_mut();
        let sid_str = wide(std::ffi::OsStr::new(LOW_INTEGRITY_SID));
        check(ConvertStringSidToSidW(sid_str.as_ptr(), &mut sid), "ConvertStringSidToSidW")?;
        let label = TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: SE_GROUP_INTEGRITY } };
        let size = std::mem::size_of::<TOKEN_MANDATORY_LABEL>() as u32 + GetLengthSid(sid);
        let ok = SetTokenInformation(dup.0, TokenIntegrityLevel, &label as *const _ as *const _, size);
        LocalFree(sid as _);
        check(ok, "SetTokenInformation")?;
        Ok(dup)
    }
}

/// Start `program args` at Low integrity in `cwd` with exactly `env`.
pub fn spawn(program: &Path, args: &[String], cwd: &Path, env: &[(OsString, OsString)]) -> io::Result<LowChild> {
    let token = low_token()?;
    let (out_r, out_w) = pipe(true)?;
    let (err_r, err_w) = pipe(true)?;
    let (in_w, in_r) = pipe(false)?;

    let mut cmdline: Vec<u16> = std::iter::once(quote(&program.to_string_lossy()))
        .chain(args.iter().map(|a| quote(a)))
        .collect::<Vec<_>>()
        .join(" ")
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let env = env_block(env);
    let cwd_w = wide(cwd.as_os_str());

    let mut si: STARTUPINFOW = unsafe { std::mem::zeroed() };
    si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = in_r.0;
    si.hStdOutput = out_w.0;
    si.hStdError = err_w.0;
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };

    unsafe {
        let job = Owned(CreateJobObjectW(std::ptr::null(), std::ptr::null()));
        if job.0.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        check(
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &limits as *const _ as *const _,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ),
            "SetInformationJobObject",
        )?;
        check(
            CreateProcessAsUserW(
                token.0,
                std::ptr::null(),
                cmdline.as_mut_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                1,
                CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
                env.as_ptr() as *const _,
                cwd_w.as_ptr(),
                &si,
                &mut pi,
            ),
            "CreateProcessAsUserW",
        )?;
        let process = Owned(pi.hProcess);
        let thread = Owned(pi.hThread);
        if AssignProcessToJobObject(job.0, process.0) == 0 {
            let e = io::Error::last_os_error();
            windows_sys::Win32::System::Threading::TerminateProcess(process.0, 1);
            return Err(e);
        }
        ResumeThread(thread.0);
        // The child has its copies; close ours so reads end when it exits.
        drop((out_w, err_w, in_r, in_w, thread));
        let stdout = File::from_raw_handle(out_r.0 as _);
        let stderr = File::from_raw_handle(err_r.0 as _);
        std::mem::forget(out_r);
        std::mem::forget(err_r);
        Ok(LowChild { process, job, stdout: Some(stdout), stderr: Some(stderr) })
    }
}

/// Label `dir` (and what's in it) Low integrity so sandboxed commands can
/// write there. Done once per folder.
pub fn prepare_folder(dir: &Path) -> io::Result<()> {
    let marker = dir.join(".sandbox");
    if marker.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("icacls")
        .arg(dir)
        .args(["/setintegritylevel", "(OI)(CI)low", "/T", "/C", "/Q"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "icacls could not label {}: {}",
            dir.display(),
            String::from_utf8_lossy(&out.stdout).trim()
        )));
    }
    std::fs::write(marker, "This folder is writable by sandboxed commands.\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn quoting_follows_windows_rules() {
        assert_eq!(quote("plain"), "plain");
        assert_eq!(quote("two words"), "\"two words\"");
        assert_eq!(quote("C:\\dir with space\\"), "\"C:\\dir with space\\\\\"");
        assert_eq!(quote("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote(""), "\"\"");
    }

    fn run(cmd: &str, cwd: &Path) -> (Option<i32>, String) {
        let env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let mut c = spawn(Path::new("C:\\Windows\\System32\\cmd.exe"), &["/d".into(), "/c".into(), cmd.into()], cwd, &env).unwrap();
        let mut out = String::new();
        c.stdout.take().unwrap().read_to_string(&mut out).unwrap();
        let mut err = String::new();
        c.stderr.take().unwrap().read_to_string(&mut err).unwrap();
        (c.wait(), out + &err)
    }

    /// The point of the sandbox: writes outside the labelled folder fail.
    #[test]
    fn low_integrity_can_write_only_in_the_prepared_folder() {
        let d = tempfile::tempdir().unwrap();
        let free = d.path().join("scratch");
        prepare_folder(&free).unwrap();
        let guarded = d.path().join("guarded.txt");
        std::fs::write(&guarded, "keep").unwrap();

        let (code, out) = run("echo hello> inside.txt && type inside.txt", &free);
        assert_eq!(code, Some(0), "{out}");
        assert!(out.contains("hello"));
        assert!(free.join("inside.txt").exists());

        // cmd.exe has its own quoting, so these paths are passed bare (temp
        // paths have no spaces).
        let g = guarded.display().to_string();
        assert!(!g.contains(' '));

        // Reading is allowed.
        let (code, out) = run(&format!("type {g}"), &free);
        assert_eq!(code, Some(0), "read failed: {out}");
        assert!(out.contains("keep"));

        // Writing and deleting outside the folder are refused.
        let (code, out) = run(&format!("echo gone> {g}"), &free);
        assert_ne!(code, Some(0), "{out}");
        assert!(out.to_lowercase().contains("denied"), "{out}");
        assert_eq!(std::fs::read_to_string(&guarded).unwrap(), "keep");
        let (_, out) = run(&format!("del /q {g}"), &free);
        assert!(guarded.exists(), "delete outside the sandbox must fail: {out}");
        let (_, out) = run(&format!("mkdir {}", d.path().join("newdir").display()), &free);
        assert!(!d.path().join("newdir").exists(), "{out}");
    }

    #[test]
    fn kill_stops_the_process() {
        let d = tempfile::tempdir().unwrap();
        prepare_folder(d.path()).unwrap();
        let env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
        let c = std::sync::Arc::new(
            spawn(Path::new("C:\\Windows\\System32\\cmd.exe"), &["/c".into(), "ping -n 30 127.0.0.1 >nul".into()], d.path(), &env).unwrap(),
        );
        let c2 = c.clone();
        let t = std::thread::spawn(move || c2.wait());
        std::thread::sleep(std::time::Duration::from_millis(300));
        let started = std::time::Instant::now();
        c.kill();
        t.join().unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }
}
