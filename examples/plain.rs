//! Laratrust without the framework: the in-memory store.
//!
//! Run with `cargo run --example plain --no-default-features`.

use laravel_laratrust::{Laratrust, MemoryStore, Result, Settings, Subject};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let laratrust = Laratrust::new(MemoryStore::new(Settings::default()));

    laratrust.create_role("editor").await?;
    laratrust.create_permission("posts.edit").await?;
    laratrust.role("editor").await?.give_permission("posts.edit").await?;

    let user = laratrust.user(Subject::user(1));
    user.add_role("editor").await?;

    println!("has editor: {}", user.has_role("admin|editor").await?);
    println!("can posts.*: {}", user.is_able_to("posts.*").await?);
    println!("report: {:?}", user.ability_report("admin", "posts.edit", false).await?);

    Ok(())
}
