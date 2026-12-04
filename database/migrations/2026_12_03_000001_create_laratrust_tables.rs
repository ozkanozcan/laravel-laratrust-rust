use laravel::db::AnyTransaction;
use crate::integration::LaratrustConfig;

/// Creates the six Laratrust tables with the table and column names (and the teams switch) of the `laratrust` config
/// section, like the migration `php artisan laratrust:migration` writes for the PHP package.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let settings = laravel::config().section::<LaratrustConfig>().settings();
    settings
        .validate()
        .map_err(|error| laravel::Error::msg(format!("laratrust: {error}")))?;
    let tables = &settings.tables;
    let keys = &settings.foreign_keys;
    let teams = settings.teams;

    tx.schema()
        .create(tables.roles.as_str(), |table| {
            table.id();
            table.string("name").unique();
            table.string("display_name").nullable();
            table.string("description").nullable();
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create(tables.permissions.as_str(), |table| {
            table.id();
            table.string("name").unique();
            table.string("display_name").nullable();
            table.string("description").nullable();
            table.timestamps();
        })
        .await?;

    if teams {
        tx.schema()
            .create(tables.teams.as_str(), |table| {
                table.id();
                table.string("name").unique();
                table.string("display_name").nullable();
                table.string("description").nullable();
                table.timestamps();
            })
            .await?;
    }

    // Roles given to users (and teams): many to many, polymorphic through `user_type`.
    tx.schema()
        .create(tables.role_user.as_str(), |table| {
            table
                .foreign_id(keys.role.as_str())
                .references(tables.roles.as_str())
                .cascade_on_update()
                .cascade_on_delete();
            table.foreign_id(keys.user.as_str());
            table.string("user_type");

            if teams {
                table
                    .foreign_id(keys.team.as_str())
                    .nullable()
                    .references(tables.teams.as_str())
                    .cascade_on_update()
                    .cascade_on_delete();
                table.unique([keys.user.as_str(), keys.role.as_str(), "user_type", keys.team.as_str()]);
            } else {
                table.primary([keys.user.as_str(), keys.role.as_str(), "user_type"]);
            }
        })
        .await?;

    tx.schema()
        .create(tables.permission_user.as_str(), |table| {
            table
                .foreign_id(keys.permission.as_str())
                .references(tables.permissions.as_str())
                .cascade_on_update()
                .cascade_on_delete();
            table.foreign_id(keys.user.as_str());
            table.string("user_type");

            if teams {
                table
                    .foreign_id(keys.team.as_str())
                    .nullable()
                    .references(tables.teams.as_str())
                    .cascade_on_update()
                    .cascade_on_delete();
                table.unique([keys.user.as_str(), keys.permission.as_str(), "user_type", keys.team.as_str()]);
            } else {
                table.primary([keys.user.as_str(), keys.permission.as_str(), "user_type"]);
            }
        })
        .await?;

    tx.schema()
        .create(tables.permission_role.as_str(), |table| {
            table
                .foreign_id(keys.permission.as_str())
                .references(tables.permissions.as_str())
                .cascade_on_update()
                .cascade_on_delete();
            table
                .foreign_id(keys.role.as_str())
                .references(tables.roles.as_str())
                .cascade_on_update()
                .cascade_on_delete();
            table.primary([keys.permission.as_str(), keys.role.as_str()]);
        })
        .await
}
