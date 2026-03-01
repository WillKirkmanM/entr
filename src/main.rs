use notify::{EventKind, RecursiveMode, Watcher};
use std::env;
use std::io::{self, BufRead};
use std::path::Path;
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::Duration;

fn main() -> notify::Result<()> {
    // 1. Parse the command to run from arguments
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() {
        eprintln!("Usage: find . -name '*.rs' | rentr <command> [args...]");
        std::process::exit(1);
    }

    let cmd_name = &args[0];
    let cmd_args = &args[1..];

    // 2. Read files to watch from standard input
    let stdin = io::stdin();
    let mut files_to_watch = Vec::new();
    
    for line in stdin.lock().lines() {
        if let Ok(path_str) = line {
            let trimmed = path_str.trim();
            if !trimmed.is_empty() {
                files_to_watch.push(trimmed.to_string());
            }
        }
    }

    if files_to_watch.is_empty() {
        eprintln!("No files provided to watch on stdin.");
        std::process::exit(1);
    }

    // 3. Set up the file watcher
    let (tx, rx) = channel();

    let mut watcher = notify::recommended_watcher(tx)?;

    let mut watch_count = 0;
    for file in &files_to_watch {
        let path = Path::new(file);
        if path.exists() {
            // We use NonRecursive because entr usually expects exact files from stdin
            match watcher.watch(path, RecursiveMode::NonRecursive) {
                Ok(_) => watch_count += 1,
                Err(e) => eprintln!("Failed to watch {}: {}", file, e),
            }
        } else {
            eprintln!("Warning: File not found: {}", file);
        }
    }

    println!("Watching {} files. Waiting for changes...", watch_count);

    // 4. The Event Loop
    loop {
        match rx.recv() {
            Ok(Ok(event)) => {
                // Filter for events that actually change file content or metadata
                if matches!(
                    event.kind,
                    EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
                ) {
                    println!("\n[rentr] File changed, running: {} {}", cmd_name, cmd_args.join(" "));
                    
                    // Execute the command
                    let mut child = match Command::new(cmd_name).args(cmd_args).spawn() {
                        Ok(c) => c,
                        Err(e) => {
                            eprintln!("Failed to start command: {}", e);
                            continue;
                        }
                    };
                    
                    // Wait for the process to finish
                    let _ = child.wait();
                    
                    // Many text editors emit multiple events on a single save.
                    // We sleep for a tiny fraction of a second, then drain any pending events 
                    // in the channel to prevent the command from running multiple times back-to-back.
                    std::thread::sleep(Duration::from_millis(100));
                    while let Ok(_) = rx.try_recv() {}
                }
            }
            Ok(Err(e)) => eprintln!("Watch error: {:?}", e),
            Err(e) => {
                eprintln!("Channel disconnected: {:?}", e);
                break;
            }
        }
    }

    Ok(())
}
