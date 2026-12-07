import { Link, usePoll } from '@inertiajs/react';
import { Download } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';

import { CopyButton } from '@/components/copy-button';
import { InvitesLog, type InviteRow } from '@/components/invites-log';
import {
    CAN,
    type Permission,
    SharedCalendars,
    type SharedCalendarRow,
    type SharingState,
} from '@/components/shared-calendars';
import { StatusMark } from '@/components/status-pill';
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/empty-state';
import AppLayout, { PageHeader } from '@/layouts/AppLayout';
import { cn } from '@/lib/utils';

type Collections =
    | { state: 'ready' }
    | { state: 'setting_up' }
    | { state: 'failed'; message: string | null }
    | { state: 'missing' };

interface MailboxDav {
    address: string;
    domain: string;
    collections: Collections;
    shared: { name: string; permission: Permission }[];
    phoneLink: string | null;
}

interface Props {
    davHost: string | null;
    mailboxes: MailboxDav[];
    sharedCalendars: SharedCalendarRow[];
    sharing: SharingState;
    invites: InviteRow[];
    answersOn: boolean;
    profileSigning: ProfileSigning;
}

type ProfileSigning =
    | { state: 'off' }
    | { state: 'signed'; name: string }
    | { state: 'failed'; problem: string | null };

const APPS = ['iPhone and Mac', 'Thunderbird', 'Android (DAVx5)', 'Other apps'] as const;
type App = (typeof APPS)[number];

export default function CalendarsIndex({
    davHost,
    mailboxes,
    sharedCalendars,
    sharing,
    invites,
    answersOn,
    profileSigning,
}: Props) {
    const [address, setAddress] = useState(mailboxes[0]?.address ?? '');
    const [app, setApp] = useState<App>('iPhone and Mac');
    const mailbox = mailboxes.find((m) => m.address === address) ?? mailboxes[0];
    // While a sharing change is being written to Radicale, check back until it's done.
    const poll = usePoll(2_000, { only: ['sharedCalendars', 'sharing', 'mailboxes'] }, { autoStart: false });
    useEffect(() => {
        if (sharing.state === 'applying') {
            poll.start();
        } else {
            poll.stop();
        }
    }, [sharing.state]);

    return (
        <AppLayout title="Calendars">
            <PageHeader
                title="Calendars"
                description={
                    davHost ? (
                        <>
                            Calendars and address books live in Radicale at <span className="font-mono">{davHost}</span>
                            . Everyone signs in with their mailbox address and password.
                        </>
                    ) : (
                        'Calendars and address books for every mailbox, with the same login as mail.'
                    )
                }
            />

            {!davHost ? (
                <Alert className="max-w-[640px]">
                    <AlertTitle>The calendar server's address isn't set</AlertTitle>
                    <AlertDescription>
                        Set MAILSERVER_DAV_HOSTNAME to the public name of Radicale, such as dav.example.com, and restart
                        the dashboard. Phones and computers connect to that name.
                    </AlertDescription>
                </Alert>
            ) : !mailbox ? (
                <EmptyState
                    title="No mailboxes yet"
                    action={
                        <Button asChild variant="outline">
                            <Link href="/mailboxes">Go to Mailboxes</Link>
                        </Button>
                    }
                >
                    Each new mailbox gets a calendar and an address book, which show up here.
                </EmptyState>
            ) : (
                <div className="flex flex-col gap-10">
                    <SharedCalendars
                        calendars={sharedCalendars}
                        mailboxes={mailboxes.map((m) => m.address)}
                        sharing={sharing}
                    />
                    <section className="flex max-w-[880px] flex-col gap-4" aria-labelledby="setup-title">
                        <div className="flex flex-wrap items-end justify-between gap-3">
                            <div className="flex flex-col gap-1">
                                <h2 id="setup-title" className="text-base font-semibold">
                                    Set up a phone or computer
                                </h2>
                                <p className="text-[13px] text-muted-foreground">
                                    What to enter in a calendar app, for one mailbox.
                                </p>
                            </div>
                            <label className="flex items-center gap-2 text-[13px]">
                                For
                                <select
                                    value={mailbox.address}
                                    onChange={(event) => setAddress(event.target.value)}
                                    className="h-[34px] rounded-md border border-input bg-card px-2.5 font-mono text-[13px]"
                                >
                                    {mailboxes.map((m) => (
                                        <option key={m.address} value={m.address}>
                                            {m.address}
                                        </option>
                                    ))}
                                </select>
                            </label>
                        </div>

                        <div className="grid gap-4 rounded-lg border bg-card p-4 md:grid-cols-[1fr_220px]">
                            <dl className="grid grid-cols-[110px_1fr] items-center gap-x-3 gap-y-1 text-[13px]">
                                <Fact label="Server" value={davHost} />
                                <Fact label="Username" value={mailbox.address} />
                                <dt className="text-muted-foreground">Password</dt>
                                <dd className="h-7 leading-7">Same as their mailbox</dd>
                                <Fact label="CalDAV URL" value={`https://${davHost}/${mailbox.address}/`} />
                                <Fact label="CardDAV URL" value={`https://${davHost}/${mailbox.address}/`} />
                            </dl>
                            <div className="flex flex-col gap-2 border-t pt-3 md:border-t-0 md:border-l md:pt-0 md:pl-4">
                                <h3 className="text-[13px] font-medium">What they'll see</h3>
                                <Seen collections={mailbox.collections} shared={mailbox.shared} />
                            </div>
                        </div>

                        <div>
                            <div role="tablist" aria-label="App" className="flex gap-1 border-b">
                                {APPS.map((label) => (
                                    <button
                                        key={label}
                                        type="button"
                                        role="tab"
                                        aria-selected={app === label}
                                        onClick={() => setApp(label)}
                                        className={cn(
                                            '-mb-px h-9 border-b-2 border-transparent px-3 text-[13px] text-muted-foreground hover:text-foreground',
                                            app === label && 'border-foreground font-medium text-foreground',
                                        )}
                                    >
                                        {label}
                                    </button>
                                ))}
                            </div>
                            <div role="tabpanel" aria-label={app} className="flex flex-col gap-3 pt-4 text-[13px]">
                                {app === 'iPhone and Mac' && <Apple mailbox={mailbox} signing={profileSigning} />}
                                {app === 'Thunderbird' && <Thunderbird davHost={davHost} mailbox={mailbox} />}
                                {app === 'Android (DAVx5)' && <Android davHost={davHost} mailbox={mailbox} />}
                                {app === 'Other apps' && (
                                    <p className="max-w-[640px]">
                                        Any CalDAV or CardDAV app (Outlook with CalDav Synchronizer, Evolution, GNOME
                                        Calendar) needs three things: the server{' '}
                                        <span className="font-mono">https://{davHost}/</span>, the mailbox address as
                                        username, and the mailbox password.
                                    </p>
                                )}
                            </div>
                        </div>
                    </section>
                    <InvitesLog invites={invites} answersOn={answersOn} />
                </div>
            )}
        </AppLayout>
    );
}

function Fact({ label, value }: { label: string; value: string }) {
    return (
        <>
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="flex min-w-0 items-center gap-1">
                <span className="truncate font-mono text-[12.5px]">{value}</span>
                <CopyButton text={value} accessibleName={`Copy ${label.toLowerCase()}`} />
            </dd>
        </>
    );
}

function Seen({ collections, shared }: { collections: Collections; shared: MailboxDav['shared'] }) {
    const own =
        collections.state === 'failed' ? (
            <div className="flex flex-col gap-1">
                <StatusMark tone="bad">Personal and Contacts not created</StatusMark>
                <span className="text-xs text-muted-foreground">
                    {collections.message ?? 'The calendar server refused.'} Resetting the mailbox password tries again.
                </span>
            </div>
        ) : collections.state === 'missing' ? (
            <div className="flex flex-col gap-1">
                <StatusMark tone="warn">Personal and Contacts not created yet</StatusMark>
                <span className="text-xs text-muted-foreground">
                    This mailbox is older than calendar setup. Resetting its password creates them.
                </span>
            </div>
        ) : null;

    return (
        <div className="flex flex-col gap-2">
            {own}
            <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[13px]">
                {!own && (
                    <>
                        <dt>Personal</dt>
                        <dd className="text-muted-foreground">their own</dd>
                    </>
                )}
                {shared.map((calendar, index) => (
                    <SharedLine key={`${index}-${calendar.name}`} {...calendar} />
                ))}
                {!own && (
                    <>
                        <dt>Contacts</dt>
                        <dd className="text-muted-foreground">address book</dd>
                    </>
                )}
                {collections.state === 'setting_up' && (
                    <dd className="col-span-2 text-xs text-muted-foreground">Being created now.</dd>
                )}
            </dl>
        </div>
    );
}

function SharedLine({ name, permission }: { name: string; permission: Permission }) {
    return (
        <>
            <dt>{name}</dt>
            <dd className="text-muted-foreground">shared, {CAN[permission].toLowerCase()}</dd>
        </>
    );
}

/** `Personal`, `Personal and Team`, `Personal, Team and Family`. */
function calendarNames(mailbox: MailboxDav): string {
    const names = ['Personal', ...mailbox.shared.map((s) => s.name)];
    return names.length === 1 ? names[0] : `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}`;
}

function Steps({ children }: { children: ReactNode }) {
    return <ol className="flex max-w-[640px] list-decimal flex-col gap-1.5 pl-5">{children}</ol>;
}

function Apple({ mailbox, signing }: { mailbox: MailboxDav; signing: ProfileSigning }) {
    return (
        <>
            <div className="flex flex-wrap gap-2">
                <Button variant="outline" asChild>
                    <a href={`/mailboxes/${encodeURIComponent(mailbox.address)}/calendar-profile`}>
                        <Download aria-hidden />
                        Download .mobileconfig
                    </a>
                </Button>
                {mailbox.phoneLink && <CopyButton text={mailbox.phoneLink} label="Copy a link for their phone" />}
            </div>
            <div className="flex flex-wrap items-start gap-6">
                <Steps>
                    <li>
                        On the iPhone or iPad, scan the code with the camera or open the link (send it in a message). On
                        a Mac, open the downloaded file.
                    </li>
                    <li>Tap Allow. iOS says "Profile Downloaded".</li>
                    <li>Open Settings, tap Profile Downloaded, then Install. Enter the mailbox password when asked.</li>
                    <li>Calendar shows {calendarNames(mailbox)}; Contacts shows Contacts.</li>
                </Steps>
                {mailbox.phoneLink && (
                    <img
                        // A new code each time the mailbox changes, so the link inside is fresh.
                        key={mailbox.address}
                        src={`/mailboxes/${encodeURIComponent(mailbox.address)}/calendar-profile/qr`}
                        alt={`QR code that opens the profile for ${mailbox.address} on a phone`}
                        width={144}
                        height={144}
                        className="rounded-md border bg-white p-1.5"
                    />
                )}
            </div>
            <p className="max-w-[640px] text-xs text-muted-foreground">
                The profile holds the server and username, never the password. {signingNote(signing)} The code and the
                phone link work for 30 minutes after this page was opened.
            </p>
        </>
    );
}

function signingNote(signing: ProfileSigning): string {
    switch (signing.state) {
        case 'signed':
            return `It is signed for ${signing.name}, so iOS shows it as verified.`;
        case 'failed':
            return signing.problem
                ? `Signing is set up but doesn't work (${signing.problem}), so it goes out unsigned and iOS labels it Unverified.`
                : 'It goes out unsigned for now, so iOS labels it Unverified.';
        case 'off':
            return "It isn't signed, so iOS labels it Unverified; that is expected.";
    }
}

function Thunderbird({ davHost, mailbox }: { davHost: string; mailbox: MailboxDav }) {
    const address = mailbox.address;
    return (
        <Steps>
            <li>Open the Calendar tab and choose New Calendar, then On the Network.</li>
            <li>
                Username: <span className="font-mono">{address}</span>. Location:{' '}
                <span className="font-mono">{davHost}</span>.
            </li>
            <li>Choose Find Calendars, enter the mailbox password, and tick {calendarNames(mailbox)}.</li>
            <li>
                For contacts: Address Book, then New Address Book, then Add CardDAV Address Book, with the same username
                and location.
            </li>
        </Steps>
    );
}

function Android({ davHost, mailbox }: { davHost: string; mailbox: MailboxDav }) {
    const address = mailbox.address;
    return (
        <>
            <Steps>
                <li>Install DAVx5 from F-Droid or Google Play.</li>
                <li>
                    Tap +, choose "Login with email address", and enter <span className="font-mono">{address}</span> and
                    the mailbox password.
                </li>
                <li>Choose "Groups are per-contact categories" and tap Create account.</li>
                <li>
                    Under CalDAV tick {calendarNames(mailbox)}; under CardDAV tick Contacts. They appear in the phone's
                    Calendar and Contacts apps after the first sync.
                </li>
            </Steps>
            <p className="max-w-[640px] text-xs text-muted-foreground">
                DAVx5 finds the server from the domain's SRV records. If that fails, choose "Login with URL and user
                name" and use <span className="font-mono">https://{davHost}/</span>.
            </p>
        </>
    );
}
