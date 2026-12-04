use app::models::{Domain, DomainPolicy, User};
use laravel::testing::prelude::*;

#[laravel::test]
async fn an_admin_may_manage_any_domain(_app: Application) -> laravel::Result<()> {
    let admin = User::factory().admin().create().await?;
    let domain = Domain::factory().create().await?;

    assert!(admin.can(DomainPolicy::create, ()).await?);
    assert!(admin.can(DomainPolicy::view, &domain).await?);
    assert!(admin.can(DomainPolicy::delete, &domain).await?);

    Ok(())
}

#[laravel::test]
async fn a_domain_owner_sees_only_their_own_domains(_app: Application) -> laravel::Result<()> {
    let own = Domain::factory().create().await?;
    let other = Domain::factory().create().await?;
    let owner = User::factory().has(User::domains, &own).create().await?;

    assert!(owner.can(DomainPolicy::view, &own).await?);
    assert!(owner.can(DomainPolicy::update, &own).await?);
    assert!(!owner.can(DomainPolicy::view, &other).await?);
    assert!(!owner.can(DomainPolicy::update, &other).await?);

    Ok(())
}

#[laravel::test]
async fn a_domain_owner_cannot_add_or_delete_domains(_app: Application) -> laravel::Result<()> {
    let own = Domain::factory().create().await?;
    let owner = User::factory().has(User::domains, &own).create().await?;

    assert!(!owner.can(DomainPolicy::create, ()).await?);
    assert!(!owner.can(DomainPolicy::delete, &own).await?);

    Ok(())
}

#[laravel::test]
async fn new_dashboard_users_default_to_domain_owner(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    assert!(!user.is_admin());

    Ok(())
}
