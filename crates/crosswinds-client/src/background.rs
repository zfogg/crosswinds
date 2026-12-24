use bevy::{
    app::{TaskPoolOptions, TaskPoolPlugin},
    prelude::*,
};

#[derive(Resource)]
pub(crate) struct StartupPriority {
    restore: bool,
}

/// Scripted clients are commonly started while the user is working elsewhere.
pub(crate) fn task_pools(automated: bool) -> TaskPoolPlugin {
    if automated {
        TaskPoolPlugin {
            task_pool_options: TaskPoolOptions {
                max_total_threads: 4,
                ..Default::default()
            },
        }
    } else {
        TaskPoolPlugin::default()
    }
}

pub(crate) fn configure(automated: bool) -> StartupPriority {
    let span = gotel::process::Span::start("client.background");
    span.attribute("automation.enabled", automated);
    if automated {
        span.attribute("task_pool.max_threads", 4_i64);
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass,
            NORMAL_PRIORITY_CLASS, SetPriorityClass,
        };
        // Respect a priority explicitly selected by the launcher.
        let process = unsafe { GetCurrentProcess() };
        let priority = unsafe { GetPriorityClass(process) };
        let success = priority != 0
            && (priority != NORMAL_PRIORITY_CLASS
                || unsafe { SetPriorityClass(process, BELOW_NORMAL_PRIORITY_CLASS) } != 0);
        let adjusted = priority == NORMAL_PRIORITY_CLASS && success;
        span.attribute("priority.adjusted", adjusted);
        span.finish(if success { "enabled" } else { "failure" }, None);
        StartupPriority {
            restore: adjusted && !automated,
        }
    }
    #[cfg(not(windows))]
    {
        span.finish("enabled", None);
        StartupPriority { restore: false }
    }
}

pub(crate) fn restore_after_startup(
    mut priority: ResMut<StartupPriority>,
    screen: Res<State<crate::menu::Screen>>,
) {
    if !priority.restore || *screen.get() == crate::menu::Screen::Loading {
        return;
    }
    priority.restore = false;
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass,
            NORMAL_PRIORITY_CLASS, SetPriorityClass,
        };
        let span = gotel::process::Span::start("client.priority_restore");
        let process = unsafe { GetCurrentProcess() };
        let current = unsafe { GetPriorityClass(process) };
        // Do not override a priority changed while loading.
        let outcome = if current == 0 {
            "failure"
        } else if current != BELOW_NORMAL_PRIORITY_CLASS {
            "unchanged"
        } else if unsafe { SetPriorityClass(process, NORMAL_PRIORITY_CLASS) } != 0 {
            "restored"
        } else {
            "failure"
        };
        span.finish(outcome, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripted_workers_are_limited_without_changing_interactive_defaults() {
        assert_eq!(task_pools(true).task_pool_options.max_total_threads, 4);
        assert_eq!(
            task_pools(false).task_pool_options.max_total_threads,
            TaskPoolOptions::default().max_total_threads
        );
    }
}
