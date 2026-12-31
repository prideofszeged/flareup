// Prevents additional console window on Windows in release, DO NOT REMOVE!!
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use clap::Parser;
use flareup_lib::dmenu::{Cli, Commands, DmenuSession};

fn main() {
    let cli = Cli::parse();
    #[cfg(target_os = "linux")]
    {
        gtk::glib::set_application_name("FlareUp");
        if let Some(root) = dirs::data_dir() {
            if let Err(error) = flareup_lib::profile::use_existing_profile(&root) {
                eprintln!("FlareUp could not open the existing profile: {error}");
                std::process::exit(1);
            }
        }
    }

    match cli.command {
        Some(Commands::Dmenu {
            case_insensitive,
            prompt,
            ..
        }) => {
            // dmenu mode: read items from stdin and launch minimal UI
            match DmenuSession::from_stdin(case_insensitive, prompt) {
                Ok(session) => {
                    flareup_lib::run_dmenu(session);
                }
                Err(e) => {
                    eprintln!("Error reading from stdin: {}", e);
                    std::process::exit(1);
                }
            }
        }
        None => {
            // Normal launcher mode
            flareup_lib::run();
        }
    }
}
