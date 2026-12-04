use ::laravel::console::{Console, command};
use ::laravel::container::Inject;

use crate::integration::config::LaratrustConfig;
use crate::integration::middleware::{DbLaratrust, into_framework};
use crate::seeder::SeederConfig;
use crate::types::{Kind, NewRecord, Subject};

/// Create the roles and permissions of the seeder file (`LARATRUST_SEEDER_FILE`, `config/laratrust_seeder.json`).
#[command("laratrust:seeder")]
pub async fn seeder(
    /// A seeder file to use instead of `LARATRUST_SEEDER_FILE`.
    #[arg(long)]
    file: Option<String>,
    /// Keep the existing roles and permissions; only the assignments are removed.
    #[arg(long)]
    keep: bool,
    config: ::laravel::config::Section<LaratrustConfig>,
    laratrust: Inject<DbLaratrust>,
    console: &mut Console,
) -> ::laravel::Result<u8> {
    let path = file.unwrap_or_else(|| config.seeder_file.clone());
    let json = match std::fs::read_to_string(&path) {
        Ok(json) => json,
        Err(error) => {
            console.error(format!("The seeder file [{path}] could not be read: {error}"));

            return Ok(1);
        }
    };
    let mut structure = SeederConfig::from_json(&json).map_err(into_framework)?;

    if keep {
        structure.truncate_tables = false;
    }

    let report = laratrust.seed(&structure).await.map_err(into_framework)?;

    console.success(format!(
        "Roles: {} created, {} existing. Permissions: {} created, {} existing.",
        report.roles_created, report.roles_existing, report.permissions_created, report.permissions_existing
    ));

    Ok(0)
}

async fn create(
    kind: Kind,
    name: String,
    display_name: Option<String>,
    description: Option<String>,
    laratrust: &DbLaratrust,
    console: &mut Console,
) -> ::laravel::Result<u8> {
    let mut record = NewRecord::new(name);
    record.display_name = display_name;
    record.description = description;

    match laratrust.create(kind, &record).await {
        Ok(created) => {
            console.success(format!("Created {kind} [{}] with key {}.", created.name, created.id));

            Ok(0)
        }
        Err(error @ crate::Error::Duplicate { .. }) => {
            console.error(error.to_string());

            Ok(1)
        }
        Err(error) => Err(into_framework(error)),
    }
}

/// Create a role.
#[command("laratrust:role")]
pub async fn role(
    /// The role's unique name.
    name: String,
    /// A human readable name.
    #[arg(long)]
    display_name: Option<String>,
    /// A description.
    #[arg(long)]
    description: Option<String>,
    laratrust: Inject<DbLaratrust>,
    console: &mut Console,
) -> ::laravel::Result<u8> {
    create(Kind::Role, name, display_name, description, &laratrust, console).await
}

/// Create a permission.
#[command("laratrust:permission")]
pub async fn permission(
    /// The permission's unique name.
    name: String,
    /// A human readable name.
    #[arg(long)]
    display_name: Option<String>,
    /// A description.
    #[arg(long)]
    description: Option<String>,
    laratrust: Inject<DbLaratrust>,
    console: &mut Console,
) -> ::laravel::Result<u8> {
    create(Kind::Permission, name, display_name, description, &laratrust, console).await
}

/// Create a team.
#[command("laratrust:team")]
pub async fn team(
    /// The team's unique name.
    name: String,
    /// A human readable name.
    #[arg(long)]
    display_name: Option<String>,
    /// A description.
    #[arg(long)]
    description: Option<String>,
    laratrust: Inject<DbLaratrust>,
    console: &mut Console,
) -> ::laravel::Result<u8> {
    create(Kind::Team, name, display_name, description, &laratrust, console).await
}

/// Give a user a role.
#[command("laratrust:add-role")]
pub async fn add_role(
    /// The user's key.
    user: i64,
    /// The role's name or key.
    role: String,
    /// Give the role in this team (a name or key).
    #[arg(long)]
    team: Option<String>,
    /// The `user_type` of the user; defaults to `LARATRUST_USER_TYPE`.
    #[arg(long)]
    user_type: Option<String>,
    config: ::laravel::config::Section<LaratrustConfig>,
    laratrust: Inject<DbLaratrust>,
    console: &mut Console,
) -> ::laravel::Result<u8> {
    let subject = Subject::new(user_type.unwrap_or_else(|| config.user_type.clone()), user);
    let handle = laratrust.user(subject);
    let handle = match team {
        Some(team) => handle.in_team(team),
        None => handle,
    };

    match handle.add_role(role.clone()).await {
        Ok(_) => {
            console.success(format!("User {user} has the role [{role}]."));

            Ok(0)
        }
        Err(error @ crate::Error::NotFound { .. }) => {
            console.error(error.to_string());

            Ok(1)
        }
        Err(error) => Err(into_framework(error)),
    }
}

/// List the roles with their permissions.
#[command("laratrust:list")]
pub async fn list(laratrust: Inject<DbLaratrust>, console: &mut Console) -> ::laravel::Result<()> {
    let roles = laratrust.all(Kind::Role).await.map_err(into_framework)?;
    let mut rows = Vec::new();

    for role in roles {
        let permissions = laratrust
            .role_by_id(role.id)
            .permissions()
            .await
            .map_err(into_framework)?
            .into_iter()
            .map(|permission| permission.name)
            .collect::<Vec<_>>()
            .join(", ");

        rows.push([role.id.to_string(), role.name, permissions]);
    }

    console.table(["ID", "Role", "Permissions"], rows);

    Ok(())
}
