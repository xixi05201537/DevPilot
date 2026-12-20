use std::io;
use std::process::{Child, Command};

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        mem::{size_of, zeroed},
        os::windows::{
            io::{AsRawHandle, FromRawHandle, OwnedHandle},
            process::CommandExt,
        },
        ptr::null,
        sync::Arc,
    };
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            JobObjects::*,
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
    };
    pub struct Tree(Arc<OwnedHandle>);
    impl Tree {
        pub fn launch(cmd: &mut Command) -> io::Result<(Child, Tree)> {
            unsafe {
                let job = CreateJobObjectW(null(), null());
                if job.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let tree = Tree(Arc::new(OwnedHandle::from_raw_handle(job)));
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                if SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) == 0
                {
                    return Err(io::Error::last_os_error());
                }
                let mut child = cmd.creation_flags(0x08000000).spawn()?;
                if AssignProcessToJobObject(job, child.as_raw_handle()) == 0 {
                    let e = io::Error::last_os_error();
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e);
                }
                Ok((child, tree))
            }
        }
        // A sleeping readiness worker must not keep a kill-on-close job alive.
        pub fn membership(&self) -> impl Fn(u32) -> bool + Send + 'static {
            let weak = Arc::downgrade(&self.0);
            move |pid| unsafe {
                let Some(job) = weak.upgrade() else {
                    return false;
                };
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if handle.is_null() {
                    return false;
                }
                let process = OwnedHandle::from_raw_handle(handle);
                let mut member = 0;
                IsProcessInJob(process.as_raw_handle(), job.as_raw_handle(), &mut member) != 0
                    && member != 0
            }
        }
        pub fn stop(&self, child: &mut Child) -> io::Result<()> {
            unsafe {
                if TerminateJobObject(self.0.as_raw_handle(), 1) == 0 && child.try_wait()?.is_none()
                {
                    return Err(io::Error::last_os_error());
                }
            }
            child.wait().map(|_| ())
        }
        pub fn metrics(child: &Child) -> Option<(u64, f64)> {
            unsafe {
                let mut mem: PROCESS_MEMORY_COUNTERS = zeroed();
                let h = child.as_raw_handle();
                let mut t = [FILETIME::default(); 4];
                if GetProcessMemoryInfo(h, &mut mem, size_of::<PROCESS_MEMORY_COUNTERS>() as u32)
                    == 0
                    || GetProcessTimes(h, &mut t[0], &mut t[1], &mut t[2], &mut t[3]) == 0
                {
                    return None;
                }
                let time = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
                Some((
                    mem.WorkingSetSize as u64 / 1048576,
                    (time(t[2]) + time(t[3])) as f64 / 1e7,
                ))
            }
        }
    }
}

#[cfg(unix)]
mod native {
    use super::*;
    use std::os::unix::process::CommandExt;
    pub struct Tree(i32);
    impl Drop for Tree {
        fn drop(&mut self) {
            unsafe {
                libc::kill(-self.0, libc::SIGKILL);
            }
        }
    }
    impl Tree {
        pub fn launch(cmd: &mut Command) -> io::Result<(Child, Tree)> {
            let child = cmd.process_group(0).spawn()?;
            let id = child.id() as i32;
            Ok((child, Tree(id)))
        }
        pub fn membership(&self) -> impl Fn(u32) -> bool + Send + 'static {
            let group = self.0;
            move |pid| pid > 0 && unsafe { libc::getpgid(pid as i32) == group }
        }
        pub fn stop(&self, child: &mut Child) -> io::Result<()> {
            unsafe {
                libc::kill(-self.0, libc::SIGTERM);
            }
            for _ in 0..30 {
                if child.try_wait()?.is_some() {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(100))
            }
            unsafe {
                libc::kill(-self.0, libc::SIGKILL);
            }
            child.wait().map(|_| ())
        }
        pub fn metrics(child: &Child) -> Option<(u64, f64)> {
            let output = Command::new("/bin/ps")
                .args(["-p", &child.id().to_string(), "-o", "rss=,time="])
                .output()
                .ok()?;
            let text = std::str::from_utf8(&output.stdout).ok()?;
            let mut it = text.split_whitespace();
            let rss = it.next()?.parse::<u64>().ok()? / 1024;
            let mut total = 0.;
            for field in it.next()?.split(':') {
                total = total * 60. + field.parse::<f64>().ok()?
            }
            Some((rss, total))
        }
    }
}
pub use native::Tree;
