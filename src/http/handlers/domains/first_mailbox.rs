use laravel::db;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::addresses::{self, MailboxRequest, ROLE_ADDRESSES};
use crate::http::handlers::domains::show;
use crate::http::handlers::mailboxes::QUOTA_PRESETS_GB;
use crate::mailserver::crypt::Password;
use crate::models::{Alias, Domain, DomainPolicy, Mailbox, User};

/// Step 4 of adding a domain. Once the domain has a mailbox, the step is behind it.
pub async fn create(Authenticated(user): Authenticated<User>, domain: Domain) -> laravel::Result<Response> {
    user.authorize(DomainPolicy::update, &domain).await?;
    if Mailbox::query()
        .filter(Mailbox::domain_id.eq(domain.id))
        .exists()
        .await?
    {
        return Ok(redirect!(show, &domain).into_response());
    }
    let free = i64::from(domain.quota_gb) - Mailbox::allocated_gb(domain.id).await?;

    Ok(inertia::render(
        "Domains/FirstMailbox",
        props! { domain => domain.name, freeGb => free, quotaPresets => QUOTA_PRESETS_GB },
    )
    .into_response())
}

#[laravel::input]
#[validate(authenticated)]
pub struct FirstMailbox {
    #[transform(lowercase)]
    #[validate(required, max_length(64))]
    local_part: String,
    #[validate(max_length(120))]
    display_name: Option<String>,
    #[validate(required, max_length(128))]
    password: String,
    #[validate(required, min_value(1), max_value(1000))]
    quota_gb: i32,
}

/// Creates the mailbox, and `postmaster@` and `abuse@` as aliases to it where they're free.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    domain: Domain,
    input: ValidRequest<FirstMailbox>,
) -> laravel::Result<Redirect> {
    user.authorize(DomainPolicy::update, &domain).await?;
    let (form, request) = input.into_parts();
    let checked = addresses::check_mailbox(
        &domain,
        MailboxRequest {
            local: form.local_part,
            display_name: form.display_name,
            password: Password::new(form.password),
            quota_gb: form.quota_gb,
        },
    )
    .await?;
    let address = checked.address.clone();

    let mut roles = Vec::new();
    for role in ROLE_ADDRESSES {
        let role_address = format!("{role}@{}", domain.name);
        let taken = role_address == address.as_str()
            || Alias::query()
                .filter(Alias::address.eq(role_address.as_str()))
                .exists()
                .await?
            || Mailbox::query()
                .filter(Mailbox::address.eq(role_address.as_str()))
                .exists()
                .await?;
        if !taken {
            roles.push(role);
        }
    }

    db::transaction(async |_tx| {
        addresses::create_mailbox(&domain, checked, &user, request.ip()).await?;
        for role in &roles {
            addresses::create_alias(&domain, Some(role), std::slice::from_ref(&address), &user).await?;
        }
        Ok(())
    })
    .await?;

    let also = roles
        .iter()
        .map(|role| format!("{role}@"))
        .collect::<Vec<_>>()
        .join(" and ");
    let toast: String = if roles.is_empty() {
        format!("{address} created.")
    } else {
        format!("{address} created, with {also} forwarding to it.")
    };
    inertia::flash("toast", toast)?;

    Ok(redirect!(show, &domain))
}
