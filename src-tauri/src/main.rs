// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clap::Parser;
use flare_lib::dmenu::{Cli, Commands, DmenuSession};

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Dmenu {
            case_insensitive,
            prompt,
            ..
        }) => {
            // dmenu mode: read items from stdin and launch minimal UI
            match DmenuSession::from_stdin(case_insensitive, prompt) {
                Ok(session) => {
                    flare_lib::run_dmenu(session);
                }
                Err(e) => {
                    eprintln!("Error reading from stdin: {}", e);
                    std::process::exit(1);
                }
            }
        }
        Some(Commands::Command { action }) => {
            let result =
                tauri::async_runtime::block_on(flare_lib::command_transport::client(action.into()));
            match result {
                Ok(response) => {
                    let ok = response.ok;
                    println!(
                        "{}",
                        serde_json::to_string(&response).unwrap_or_else(|_| {
                            "{\"version\":1,\"ok\":false,\"error\":\"invalid_response\"}".into()
                        })
                    );
                    if !ok {
                        std::process::exit(1);
                    }
                }
                Err(code) => {
                    println!(
                        "{{\"version\":1,\"ok\":false,\"error\":{}}}",
                        serde_json::to_string(code)
                            .unwrap_or_else(|_| "\"service_unavailable\"".into())
                    );
                    std::process::exit(1);
                }
            }
        }
        None => {
            // Normal launcher mode
            flare_lib::run();
        }
    }
}
