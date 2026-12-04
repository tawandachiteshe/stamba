use app::models::{Domain, User};
use laravel::model::create;
use laravel::testing::prelude::*;

const SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";

#[laravel::test]
async fn admins_see_which_server_they_manage(app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().with_two_factor(SECRET, &[]).create().await?;

    app.get("/")
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .has("server.hostname")
        .has_count("ownedDomains", 0);

    Ok(())
}

#[laravel::test]
async fn domain_owners_see_only_their_own_domains_and_no_server_details(app: Application) -> laravel::Result<()> {
    let own = create!(Domain::factory() { name: "kopje-dental.co.zw" }).await?;
    create!(Domain::factory() { name: "someone-else.co.zw" }).await?;
    let owner = User::factory().has(User::domains, &own).create().await?;

    app.get("/")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .equals("server", serde_json::Value::Null)
        .equals("ownedDomains", serde_json::json!(["kopje-dental.co.zw"]));

    Ok(())
}
