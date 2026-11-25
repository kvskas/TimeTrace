use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const TASK_NAME: &str = "TimeTraceAutoStart";
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Check whether the elevated Windows Scheduled Task exists.
#[cfg(windows)]
pub fn is_autostart_enabled() -> bool {
    Command::new("schtasks")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn is_autostart_enabled() -> bool {
    false
}

/// Enable or disable elevated autostart via Windows Task Scheduler (RunLevel = Highest).
#[cfg(windows)]
pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("无法获取当前程序路径: {}", e))?;
        let exe_str = exe.to_string_lossy();
        let tr = format!("\"{}\" --autostart", exe_str);
        let out = Command::new("schtasks")
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/TR",
                &tr,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("执行 schtasks 失败: {}", e))?;

        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            return Err(format!(
                "创建开机自启计划任务失败: {} {}",
                err.trim(),
                stdout.trim()
            ));
        }
        Ok(())
    } else {
        let out = Command::new("schtasks")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("执行 schtasks 删除失败: {}", e))?;

        // Ignore error if task did not exist
        if !out.status.success() && is_autostart_enabled() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(format!("删除开机自启计划任务失败: {}", err.trim()));
        }
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn set_autostart_enabled(_enabled: bool) -> Result<(), String> {
    Ok(())
}
