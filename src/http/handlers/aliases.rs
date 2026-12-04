use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;

use crate::addresses;
use crate::models::{Alias, AliasPolicy, AuditAction, AuditLog, Domain, DomainPolicy, JobRun, Mailbox, Progress, User};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AliasRow {
    id: u64,
    address: String,
    domain: String,
    catch_all: bool,
    destinations: Vec<Destination>,
    server: Progress,
    created_at: Timestamp,
}

#[derive(Serialize)]
struct Destination {
    address: String,
    /// Leaves this server, so it relies on SRS to pass SPF at the other end.
    external: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let domains = if user.is_admin() {
        Domain::query().order_by(Domain::name.asc()).get().await?
    } else {
        user.domains().query().order_by(Domain::name.asc()).get().await?
    };
    let local_domains: Vec<String> = Domain::query().get().await?.into_iter().map(|d| d.name).collect();

    let mut rows = Vec::new();
    let mut mailboxes = Vec::new();
    for domain in &domains {
        let aliases = Alias::query()
            .with(Alias::destinations)
            .filter(Alias::domain_id.eq(domain.id))
            .order_by(Alias::address.asc())
            .get()
            .await?;
        for alias in aliases {
            let destinations = alias
                .targets()
                .into_iter()
                .map(|address| {
                    let target_domain = address.rsplit('@').next().unwrap_or_default();
                    Destination {
                        external: !local_domains.iter().any(|d| d == target_domain),
                        address,
                    }
                })
                .collect();
            rows.push(AliasRow {
                id: alias.id,
                server: JobRun::progress_of(&alias.address).await?,
                catch_all: alias.is_catch_all(),
                address: alias.address,
                domain: domain.name.clone(),
                destinations,
                created_at: alias.created_at,
            });
        }
        mailboxes.extend(
            Mailbox::query()
                .filter(Mailbox::domain_id.eq(domain.id))
                .order_by(Mailbox::address.asc())
                .get()
                .await?
                .into_iter()
                .map(|mailbox| mailbox.address),
        );
    }
    // Catch-alls sort after the domain's named aliases.
    rows.sort_by(|a, b| (&a.domain, a.catch_all, &a.address).cmp(&(&b.domain, b.catch_all, &b.address)));
    let names: Vec<String> = domains.into_iter().map(|domain| domain.name).collect();

    Ok(inertia::render(
        "Aliases/Index",
        props! { aliases => rows, domains => names, mailboxes },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewAlias {
    /// Empty for the domain's catch-all.
    #[transform(lowercase)]
    #[validate(max_length(64))]
    local_part: Option<String>,
    #[transform(lowercase)]
    #[validate(required)]
    domain: String,
    destinations: Vec<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    input: ValidRequest<NewAlias>,
) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    let Some(domain) = Domain::query()
        .filter(Domain::name.eq(form.domain.as_str()))
        .first()
        .await?
    else {
        invalid!(domain => "Pick one of your domains.");
    };
    user.authorize(DomainPolicy::update, &domain).await?;
    let local = form
        .local_part
        .as_deref()
        .map(str::trim)
        .filter(|local| !local.is_empty());
    let address = if let Some(local) = local {
        addresses::new_address(local, &domain).await?.to_string()
    } else {
        let key = format!("@{}", domain.name);
        if Alias::query().filter(Alias::address.eq(key.as_str())).exists().await? {
            invalid!(local_part => format!("{} already has a catch-all. Edit that one instead.", domain.name));
        }
        key
    };
    let targets = addresses::destinations(&form.destinations).await?;
    if targets.iter().any(|target| target.as_str() == address) {
        invalid!(destinations => "An alias can't deliver to itself.");
    }

    db::transaction(async |_tx| {
        addresses::create_alias(&domain, local, &targets, &user).await?;
        AuditLog::record(
            AuditAction::AliasCreated,
            &address,
            Some(domain.id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash(
        "toast",
        format!("{address} created. The mail server picks it up within a few seconds."),
    )?;

    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct ChangedAlias {
    destinations: Vec<String>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    alias: Alias,
    input: ValidRequest<ChangedAlias>,
) -> laravel::Result<Redirect> {
    user.authorize(AliasPolicy::update, &alias).await?;
    let (form, request) = input.into_parts();
    let targets = addresses::destinations(&form.destinations).await?;
    if targets.iter().any(|target| target.as_str() == alias.address) {
        invalid!(destinations => "An alias can't deliver to itself.");
    }
    let domain = Domain::query().find_or_fail(alias.domain_id).await?;

    db::transaction(async |_tx| {
        addresses::set_destinations(&alias, &domain, &targets, &user).await?;
        AuditLog::record(
            AuditAction::AliasChanged,
            &alias.address,
            Some(domain.id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash("toast", format!("{} updated.", alias.address))?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    alias: Alias,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(AliasPolicy::delete, &alias).await?;
    let domain = Domain::query().find_or_fail(alias.domain_id).await?;
    let address = alias.address.clone();

    db::transaction(async |_tx| {
        addresses::delete_alias(alias.clone(), &domain, &user).await?;
        AuditLog::record(
            AuditAction::AliasDeleted,
            &address,
            Some(domain.id),
            &user,
            request.ip(),
        )
        .await?;
        Ok(())
    })
    .await?;

    inertia::flash("toast", format!("{address} deleted."))?;

    Ok(Redirect::back())
}
