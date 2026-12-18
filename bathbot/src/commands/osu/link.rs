use bathbot_macros::{SlashCommand, command};
use bathbot_util::{
    Authored, MessageBuilder,
    constants::{GENERAL_ISSUE, OSU_API_ISSUE},
};
use eyre::{Report, Result};
use rosu_v2::prelude::OsuError;
use twilight_interactions::command::{CommandModel, CreateCommand};

use crate::{
    Context,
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

async fn slash_link(mut command: InteractionCommand) -> Result<()> {
    let Link { name } = Link::from_interaction(command.input_data())?;
    let author = command.user()?;
    let name = name.trim();

    let user = match Context::osu().user(name).await {
        Ok(user) => user,
        Err(OsuError::NotFound) => {
            let content = format!("User `{name}` was not found on DesgracadaoOsu!");

            command.error(content).await?;

            return Ok(());
        }
        Err(err) => {
            let _ = command.error(OSU_API_ISSUE).await;

            return Err(Report::new(err).wrap_err("Failed to get user for link"));
        }
    };

    let mut config = match Context::user_config().with_osu_id(author.id).await {
        Ok(config) => config,
        Err(err) => {
            let _ = command.error(GENERAL_ISSUE).await;

            return Err(err);
        }
    };

    Context::osu_user().store(&user, user.mode).await;
    config.osu = Some(user.user_id);

    if let Err(err) = Context::user_config().store(author.id, &config).await {
        let _ = command.error(GENERAL_ISSUE).await;

        return Err(err);
    }

    let content = format!(
        "Linked to **{}** (<https://desgracadaoosu.games/u/{}>)",
        user.username, user.user_id
    );
    command.update(MessageBuilder::new().embed(content)).await?;

    Ok(())
}

async fn slash_unlink(command: InteractionCommand) -> Result<()> {
    let author = command.user()?;

    let mut config = match Context::user_config().with_osu_id(author.id).await {
        Ok(config) => config,
        Err(err) => {
            let _ = command.error(GENERAL_ISSUE).await;

            return Err(err);
        }
    };

    config.osu.take();

    if let Err(err) = Context::user_config().store(author.id, &config).await {
        let _ = command.error(GENERAL_ISSUE).await;

        return Err(err);
    }

    let builder = MessageBuilder::new().embed("Your discord is no longer linked");
    command.update(builder).await?;

    Ok(())
}

#[command]
#[desc("Deprecated command, use the slash command `/link` instead")]
#[flags(SKIP_DEFER)]
#[group(AllModes)]
async fn prefix_link(msg: &Message) -> Result<()> {
    let content = "This command is deprecated and no longer works.\n\
        Use the slash command `/link name:<your username>` instead.";

    msg.error(content).await?;

    Ok(())
}
