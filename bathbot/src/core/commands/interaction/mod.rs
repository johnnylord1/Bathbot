use std::{iter::Copied, pin::Pin, sync::OnceLock};

use eyre::Result;
use futures::Future;
use linkme::distributed_slice;
use radix_trie::{Trie, TrieCommon, iter::Keys};
use twilight_model::application::command::{Command, CommandType};

pub use self::command::{InteractionCommandKind, MessageCommand, SlashCommand};

mod command;

#[distributed_slice]
pub static __SLASH_COMMANDS: [SlashCommand] = [..];

#[distributed_slice]
pub static __MSG_COMMANDS: [MessageCommand] = [..];

/// Chat commands without a prefix equivalent.
const SLASH_ONLY: &[&str] = &[
    "builder",
    "config",
    "higherlower",
    "matchcompare",
    "osekai",
    "owner",
    "render",
    "serverleaderboard",
    "skin",
];

static INTERACTION_COMMANDS: OnceLock<InteractionCommands> = OnceLock::new();

pub struct InteractionCommands(Trie<&'static str, InteractionCommandKind>);

pub type CommandResult = Pin<Box<dyn Future<Output = Result<()>> + 'static + Send>>;

type CommandKeys<'t> = Copied<Keys<'t, &'static str, InteractionCommandKind>>;

impl InteractionCommands {
    pub fn get() -> &'static Self {
        INTERACTION_COMMANDS.get_or_init(|| {
            let mut trie = Trie::new();

            for cmd in __SLASH_COMMANDS {
                trie.insert(cmd.name, InteractionCommandKind::Chat(cmd));
            }

            for cmd in __MSG_COMMANDS {
                trie.insert(cmd.name, InteractionCommandKind::Message(cmd));
            }

            InteractionCommands(trie)
        })
    }

    pub fn command(&self, command: &str) -> Option<InteractionCommandKind> {
        self.0.get(command).copied()
    }

    /// Returns the command only if it is registered with Discord.
    pub fn get_command(command: &str) -> Option<InteractionCommandKind> {
        Self::get()
            .command(command)
            .filter(InteractionCommandKind::is_registered)
    }

    /// Commands to register with Discord. Chat commands that also exist as
    /// prefix commands (`!rs`, `!top`, ...) are left out; only those without
    /// a prefix version stay as slash commands.
    pub fn collect(&self) -> Vec<Command> {
        self.0
            .values()
            .map(InteractionCommandKind::create)
            .filter(|cmd| {
                cmd.kind != CommandType::ChatInput || SLASH_ONLY.contains(&cmd.name.as_str())
            })
            .collect()
    }

    pub fn names(&self) -> CommandKeys<'_> {
        self.0.keys().copied()
    }

    pub fn descendants(&self, prefix: &str) -> Option<CommandKeys<'_>> {
        self.0
            .get_raw_descendant(prefix)
            .map(|sub| sub.keys().copied())
    }

    pub fn set_ids(commands: &[Command]) {
        let this = Self::get();

        for cmd in commands {
            let Some(id) = cmd.id else { continue };
            let name = &cmd.name;

            let cmd = this
                .command(name)
                .unwrap_or_else(|| panic!("unknown command `{name}`"));

            match cmd {
                InteractionCommandKind::Chat(cmd) => {
                    cmd.id.set(id).expect("command id has already been set");
                }
                InteractionCommandKind::Message(cmd) => {
                    cmd.id.set(id).expect("command id has already been set");
                }
            }
        }
    }
}
