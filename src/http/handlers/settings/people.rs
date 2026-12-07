use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::{ValidRequest, invalid};
use serde::Serialize;

use super::{admin_only, not_yourself};
use crate::config::mailserver::DashboardMailbox;
use crate::invitations::{Token, VALID_DAYS};
use crate::jobs::SendInvitation;
use crate::models::{AuditAction, AuditLog, Domain, Role, User};

/// Whether they can sign in yet.
#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
enum Access {
    Active,
    Invited,
    InvitationExpired,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Person {
    id: u64,
    name: String,
    email: String,
    role: Role,
    domains: Vec<String>,
    two_factor: bool,
    access: Access,
    last_active_at: Option<Timestamp>,
    you: bool,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    dashboard: Section<DashboardMailbox>,
) -> laravel::Result<Page> {
    admin_only(&user)?;
    let expired_before = laravel::now().minus(VALID_DAYS.days()).timestamp();
    let mut people = Vec::new();
    for person in User::query().order_by(User::name.asc()).get().await? {
        let domains = person
            .domains()
            .query()
            .order_by(Domain::name.asc())
            .get()
            .await?
            .into_iter()
            .map(|domain| domain.name)
            .collect();
        people.push(Person {
            id: person.id,
            access: match (person.is_invited(), person.invited_at) {
                (false, _) => Access::Active,
                (true, Some(at)) if at >= expired_before => Access::Invited,
                (true, _) => Access::InvitationExpired,
            },
            two_factor: person.has_two_factor(),
            you: person.id == user.id,
            name: person.name,
            email: person.email,
            role: person.role,
            domains,
            last_active_at: person.last_active_at,
        });
    }
    let domains: Vec<String> = Domain::query()
        .order_by(Domain::name.asc())
        .get()
        .await?
        .into_iter()
        .map(|domain| domain.name)
        .collect();

    Ok(inertia::render(
        "Settings/People",
        props! {
            people => people,
            domains => domains,
            canEmail => dashboard.credentials().is_some(),
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewPerson {
    #[validate(required, max_length(120))]
    name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(254))]
    email: String,
    role: Role,
    #[validate(max_items(500))]
    domains: Vec<String>,
}

/// Invites someone: their login is made without a usable password, and they choose one from
/// the emailed link.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    dashboard: Section<DashboardMailbox>,
    input: ValidRequest<NewPerson>,
) -> laravel::Result<Redirect> {
    admin_only(&user)?;
    let (form, request) = input.into_parts();
    let name = form.name.trim();
    let email = form.email.trim();
    if User::query().filter(User::email.eq(email)).exists().await? {
        invalid!(email => "Someone with this email can already sign in.");
    }
    let domains = super::domain_assignments::domain_ids(&form.domains).await?;
    if form.role == Role::DomainOwner && domains.is_empty() {
        invalid!(domains => "Pick at least one domain for them to manage.");
    }
    let random = || Token::new().map_err(|error| laravel::Error::msg(error.to_string()));
    // Nobody knows either: the password is replaced when they accept, and the token marks them
    // invited until `SendInvitation` or a copied link issues the real one.
    let (unusable_password, placeholder) = (random()?, random()?);
    let emailed = dashboard.credentials().is_some();

    db::transaction(async |_tx| {
        let person = create!(User {
            name,
            email,
            password: unusable_password.as_str(),
            role: form.role,
            invited_at: Some(laravel::now()),
            invitation_token: Some(placeholder.digest()),
        })
        .await?;
        if form.role == Role::DomainOwner {
            person.domains().attach(domains.as_slice()).await?;
        }
        AuditLog::record(AuditAction::PersonInvited, email, None, &user, request.ip()).await?;
        if emailed {
            SendInvitation {
                user_id: person.id,
                by: user.name.clone(),
            }
            .dispatch()
            .await?;
        }
        Ok(())
    })
    .await?;

    inertia::flash(
        "toast",
        if emailed {
            format!("Invitation sent to {email}.")
        } else {
            format!("{name} added. Email isn't set up here, so copy their invite link from the row's menu.")
        },
    )?;
    Ok(Redirect::back())
}

/// Removes someone's dashboard login. Their mailboxes, if any, are untouched; what they did
/// stays in the audit log.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    person: User,
    request: Request,
) -> laravel::Result<Redirect> {
    admin_only(&user)?;
    not_yourself(&user, &person)?;
    let email = person.email.clone();
    db::transaction(async |_tx| {
        person.clone().delete().await?;
        AuditLog::record(AuditAction::PersonRemoved, &email, None, &user, request.ip()).await?;
        Ok(())
    })
    .await?;
    inertia::flash("toast", format!("{email} can no longer sign in."))?;
    Ok(Redirect::back())
}
