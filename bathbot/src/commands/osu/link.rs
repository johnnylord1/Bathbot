use bathbot_macros::{SlashCommand, command};
use bathbot_util::{
    Authored, MessageBuilder,
    constants::{GENERAL_ISSUE, OSU_API_ISSUE},
};
use eyre::{Report, Result};
use rosu_v2::prelude::OsuError;
use twilight_interactions::command::{CommandModel, CreateCommand};
use twilight_model::id::{Id, marker::UserMarker};

use crate::{
    Context,
    core::commands::prefix::Args,
    util::{ChannelExt, InteractionCommandExt, interaction::InteractionCommand},
};

#[derive(CommandModel, CreateCommand, SlashCommand)]
#[command(
    name = "link",
    desc = "Link your discord to a DesgracadaoOsu! profile",
    help = "Link your discord to a DesgracadaoOsu! profile.\n\
    Commands without a username will then use the linked profile.\n\
    To unlink, use the `/unlink` command."
)]
#[flags(EPHEMERAL)]
pub struct Link {
    #[command(desc = "Your DesgracadaoOsu! username")]
    name: String,
}

#[derive(CommandModel, CreateCommand, SlashCommand)]
#[command(
    name = "unlink",
    desc = "Unlink your discord from its DesgracadaoOsu! profile"
)]
#[flags(EPHEMERAL)]
pub struct Unlink;

enum LinkOutcome {
    Linked { username: String, user_id: u32 },
    NotFound,
    Unlinked,
}

async fn link_user(author: Id<UserMarker>, name: &str) -> Result<LinkOutcome> {
    let user = match Context::osu().user(name).await {
        Ok(user) => user,
        Err(OsuError::NotFound) => return Ok(LinkOutcome::NotFound),
        Err(err) => return Err(Report::new(err).wrap_err("Failed to get user for link")),
    };

    let mut config = Context::user_config().with_osu_id(author).await?;
    Context::osu_user().store(&user, user.mode).await;
    config.osu = Some(user.user_id);
    Context::user_config().store(author, &config).await?;

    Ok(LinkOutcome::Linked {
        username: user.username.as_str().to_owned(),
        user_id: user.user_id,
    })
}

async fn unlink_user(author: Id<UserMarker>) -> Result<LinkOutcome> {
    let mut config = Context::user_config().with_osu_id(author).await?;
    config.osu.take();
    Context::user_config().store(author, &config).await?;

    Ok(LinkOutcome::Unlinked)
}

impl LinkOutcome {
    fn content(&self, name: &str) -> Result<String, String> {
        match self {
            Self::Linked { username, user_id } => Ok(format!(
                "Linked to **{username}** (<https://desgracadaoosu.games/u/{user_id}>)"
            )),
            Self::NotFound => Err(format!("User `{name}` was not found on DesgracadaoOsu!")),
            Self::Unlinked => Ok("Your discord is no longer linked".to_owned()),
        }
    }
}

async fn slash_link(mut command: InteractionCommand) -> Result<()> {
    let Link { name } = Link::from_interaction(command.input_data())?;
    let author = command.user()?;
    let name = name.trim();

    match link_user(author.id, name).await {
        Ok(outcome) => match outcome.content(name) {
            Ok(content) => command.update(MessageBuilder::new().embed(content)).await?,
            Err(content) => command.error(content).await?,
        },
        Err(err) => {
            let _ = command.error(OSU_API_ISSUE).await;

            return Err(err);
        }
    };

    Ok(())
}

async fn slash_unlink(command: InteractionCommand) -> Result<()> {
    let author = command.user()?;

    match unlink_user(author.id).await {
        Ok(outcome) => {
            let content = outcome.content("").unwrap_or_default();
            command.update(MessageBuilder::new().embed(content)).await?;
        }
        Err(err) => {
            let _ = command.error(GENERAL_ISSUE).await;

            return Err(err);
        }
    }

    Ok(())
}

#[command]
#[desc("Link your discord to a DesgracadaoOsu! profile")]
#[usage("[username]")]
#[example("daSilva7Sacana")]
#[flags(SKIP_DEFER)]
#[group(AllModes)]
async fn prefix_link(msg: &Message, args: Args<'_>) -> Result<()> {
    let name = args.rest().trim().trim_matches('"').trim();

    if name.is_empty() {
        msg.error("Use `!link <your DesgracadaoOsu! username>`").await?;

        return Ok(());
    }

    match link_user(msg.author.id, name).await {
        Ok(outcome) => match outcome.content(name) {
            Ok(content) => {
                msg.create_message(MessageBuilder::new().embed(content), None)
                    .await?;
            }
            Err(content) => {
                msg.error(content).await?;
            }
        },
        Err(err) => {
            let _ = msg.error(OSU_API_ISSUE).await;

            return Err(err);
        }
    }

    Ok(())
}

#[command]
#[desc("Unlink your discord from its DesgracadaoOsu! profile")]
#[flags(SKIP_DEFER)]
#[group(AllModes)]
async fn prefix_unlink(msg: &Message) -> Result<()> {
    match unlink_user(msg.author.id).await {
        Ok(outcome) => {
            let content = outcome.content("").unwrap_or_default();
            msg.create_message(MessageBuilder::new().embed(content), None)
                .await?;
        }
        Err(err) => {
            let _ = msg.error(GENERAL_ISSUE).await;

            return Err(err);
        }
    }

    Ok(())
}
