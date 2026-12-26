//! Ending a program together with everything it started.
//!
//! Ending only the program leaves what it started running: a terminal's shell leaves its children, and git leaves
//! the filter programs a trusted repository names. `ProcessTree` is the way to end the lot, on each platform: a Job
//! Object on Windows, a process group on Unix.
//!
//! What it does not do: a program that deliberately leaves its group (`setsid`) escapes on Unix; on Windows a
//! descendant started in the moment between the spawn and the assignment to the job escapes, and if the system
//! refuses the job nothing but the program itself is ended. And on Windows the job also ends whatever a program
//! left behind when it exits normally (the job is closed when the `ProcessTree` is dropped); on Unix that is left.

use std::process::{Child, Command};

/// A Windows Job Object that holds a session's whole process tree, so ending the session ends everything
/// the shell started, and so nothing is left behind if the app itself dies (the job's handle closes with
/// it). TerminateProcess on the shell alone, which is all a plain kill does, leaves its children running.
#[cfg(windows)]
pub mod job {
    use std::mem::{size_of, zeroed};
    use std::os::windows::io::RawHandle;
    use std::ptr::null;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub struct Job(HANDLE);

    // A job handle is only ever used through the thread-safe Win32 calls below.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// A job that kills its processes when closed, with the given process in it. None if Windows refuses,
        /// in which case the session still works and only loses the tree-kill.
        pub fn holding(process: RawHandle) -> Option<Job> {
            unsafe {
                let handle = CreateJobObjectW(null(), null());
                if handle.is_null() {
                    return None;
                }
                let job = Job(handle);
                if !job.set_kill_on_close(true) || AssignProcessToJobObject(handle, process as HANDLE) == 0 {
                    return None;
                }
                Some(job)
            }
        }

        fn set_kill_on_close(&self, on: bool) -> bool {
            unsafe {
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                if on {
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                }
                SetInformationJobObject(
                    self.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const core::ffi::c_void,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) != 0
            }
        }

        /// Ends every process in the job.
        pub fn terminate(&self) {
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }

        /// Lets the processes outlive the job: used when the shell ended on its own, so a program the user
        /// left running on purpose is not killed behind their back.
        pub fn disarm(&self) {
            self.set_kill_on_close(false);
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// A program and its descendants, ended together.
pub struct ProcessTree {
    #[cfg(windows)]
    job: Option<job::Job>,
    #[cfg(unix)]
    group: i32,
}

impl ProcessTree {
    /// To be called on the command before it is spawned: on Unix it puts the program in a process group of its own,
    /// so the group can be ended. (Windows needs nothing before the spawn.)
    pub fn prepare(command: &mut Command) {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(not(unix))]
        {
            let _ = command;
        }
    }

    /// To be called right after the spawn, for the child that `prepare` was called for. If the system refuses the
    /// job, only the program itself can be ended later.
    pub fn adopt(child: &Child) -> ProcessTree {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            ProcessTree { job: job::Job::holding(child.as_raw_handle()) }
        }
        #[cfg(unix)]
        {
            ProcessTree { group: child.id() as i32 }
        }
    }

    /// Ends the program and everything it started. To be called before the program has been waited for: the group
    /// id is the program's pid, which belongs to it only until it has been reaped.
    pub fn kill(&self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.terminate();
        }
        #[cfg(unix)]
        // SAFETY: kill(2) with a negative pid signals a process group; it reads no memory of ours.
        unsafe {
            libc::kill(-self.group, libc::SIGKILL);
        }
    }

    /// Ends any lingering descendants after the leader was already reaped (Windows Job object only; no-op on Unix
    /// where the leader's PID may be reused once reaped).
    pub fn kill_after_exit(&self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.terminate();
        }
    }
}
