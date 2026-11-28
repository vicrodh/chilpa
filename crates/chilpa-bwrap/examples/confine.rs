//! Runs a process plugin in the sandbox Chilpa would start it in, and
//! relays its channel: each line on standard input is a request sent to it,
//! each answer is printed. A plugin's own smoke scripts drive it through
//! this to test the plugin confined, without Chilpa and without a profile.
//!
//! confine <package folder> <plugin id> <data folder> <cache folder> [--network]

#[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
fn main() {
    use std::io::BufRead;
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if arguments.len() < 4 {
        eprintln!("usage: confine <package folder> <plugin id> <data folder> <cache folder> [--network]");
        std::process::exit(2);
    }
    let network = arguments.iter().any(|argument| argument == "--network");
    let paths = chilpa_bwrap::NativePaths {
        folder: arguments[0].clone().into(),
        data: arguments[2].clone().into(),
        cache: arguments[3].clone().into(),
        export: None,
        private: Vec::new(),
    };
    let launcher = chilpa_bwrap::launcher();
    if let Err(reason) = launcher.availability() {
        eprintln!("confine: process plugins cannot start here: {reason:?}");
        std::process::exit(1);
    }
    if let Err(reason) = launcher.preflight(&paths.folder) {
        eprintln!("confine: the plugin cannot run here: {reason:?}");
        std::process::exit(1);
    }
    let notice = Box::new(|method: &str, params: &serde_json::Value| eprintln!("notice {method} {params}"));
    let Ok(launched) = launcher.launch(&paths, &arguments[1], 2 << 30, network, notice) else {
        eprintln!("confine: the sandbox could not start");
        std::process::exit(1);
    };
    let (data, cache) = &launched.guest_directories;
    eprintln!("confine: started; data {} cache {}", data.display(), cache.display());
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(request) = serde_json::from_str::<serde_json::Value>(&line) else {
            eprintln!("confine: not JSON: {line}");
            continue;
        };
        let method = request["method"].as_str().unwrap_or_default();
        let timeout = std::time::Duration::from_secs(request["timeout"].as_u64().unwrap_or(30));
        match launched.client.call(method, request["params"].clone(), timeout) {
            Ok(result) => println!("{}", serde_json::json!({"method": method, "result": result})),
            Err(error) => println!("{}", serde_json::json!({"method": method, "error": error.to_string()})),
        }
    }
    launched.client.stop();
    launched.process.terminate();
    launched.process.wait();
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn main() {}
