import { Link } from '@inertiajs/react';
import { Download } from 'lucide-react';

import { CopyButton } from '@/components/copy-button';
import { RecordTable, Td, Th, TypeTag } from '@/components/dns';
import { DomainSteps } from '@/components/domain-steps';
import { Button } from '@/components/ui/button';
import AppLayout from '@/layouts/AppLayout';

type Purpose = 'mx' | 'spf' | 'dkim' | 'dmarc' | 'autoconfig' | 'autodiscover' | 'caldav' | 'carddav';

interface DnsRecord {
    type: 'MX' | 'TXT' | 'CNAME' | 'SRV';
    purpose: Purpose;
    host: string;
    fqdn: string;
    ttl: number;
    value: string;
    required: boolean;
}

interface Props {
    domain: string;
    records: DnsRecord[];
    reverseDns: { publicIp: string | null; hostname: string; provider: string | null } | null;
}

const GROUPS: { title: string; lede: string; purposes: Purpose[] }[] = [
    {
        title: 'Receive mail',
        lede: 'Tells the rest of the internet where to deliver mail for this domain.',
        purposes: ['mx'],
    },
    {
        title: 'Prove mail is really from you',
        lede: 'Without these three, Gmail and Outlook will send this domain to spam or reject it.',
        purposes: ['spf', 'dkim', 'dmarc'],
    },
    {
        title: 'Help apps find their settings',
        lede: 'Lets Thunderbird, Outlook, iOS and DAVx5 fill in server details from an email address and password.',
        purposes: ['autoconfig', 'autodiscover', 'caldav', 'carddav'],
    },
];

function why(record: DnsRecord, domain: string): string {
    switch (record.purpose) {
        case 'mx':
            return `Mail for anyone@${domain} comes to this server. The 10 is a priority; with one server any number works.`;
        case 'spf':
            return `Only the servers in your MX record may send as ${domain}; -all tells receivers to reject anything else.`;
        case 'dkim':
            return 'The server signs every outgoing message; receivers check the signature against this public key. RSA 2048.';
        case 'dmarc':
            return 'What receivers do when SPF or DKIM fail, and where they send daily reports. Start at p=none, then move to quarantine after two weeks of clean reports.';
        case 'autoconfig':
            return 'Thunderbird and most Android mail apps fetch IMAP and SMTP settings here.';
        case 'autodiscover':
            return 'Outlook and Apple Mail look here for the same settings.';
        case 'caldav':
            return 'Calendar apps find the CalDAV server (Radicale) over HTTPS on port 443.';
        case 'carddav':
            return 'Contacts apps find the CardDAV server the same way.';
    }
}

export default function DomainRecords({ domain, records, reverseDns }: Props) {
    const all = records.map((r) => `${r.fqdn}\t${r.ttl}\tIN\t${r.type}\t${r.value}`).join('\n');

    return (
        <AppLayout title={`DNS records for ${domain}`}>
            <div className="flex max-w-[1040px] flex-col gap-7">
                <div className="flex flex-col gap-1.5">
                    <Link href="/domains" className="text-[13px] text-muted-foreground hover:underline">
                        Domains
                    </Link>
                    <h1 className="text-[22px] leading-7 font-semibold tracking-[-0.01em]">
                        Add <span className="font-mono font-medium">{domain}</span>
                    </h1>
                </div>
                <DomainSteps current={2} />
                <div className="flex flex-wrap items-end justify-between gap-4">
                    <p className="max-w-[600px] text-muted-foreground">
                        <span className="text-foreground">
                            Add these {records.length} records where {domain}'s DNS is hosted.
                        </span>{' '}
                        If your DNS host has a proxy switch (Cloudflare's orange cloud), turn it off for the CNAME
                        records. Nothing changes for mail until the next step sees every record.
                    </p>
                    <div className="flex gap-2">
                        <CopyButton text={all} label="Copy all" className="h-9 px-3.5 text-sm" />
                        <Button variant="outline" asChild>
                            <a href={`/domains/${domain}/records/zone`} download>
                                <Download aria-hidden />
                                Zone file
                            </a>
                        </Button>
                    </div>
                </div>
                {GROUPS.map((group) => {
                    const inGroup = records.filter((r) => group.purposes.includes(r.purpose));
                    if (inGroup.length === 0) {
                        return null;
                    }

                    return (
                        <section key={group.title} className="flex flex-col gap-2.5">
                            <div className="flex flex-col gap-0.5">
                                <h2 className="text-[15px] font-semibold">{group.title}</h2>
                                <p className="text-[13px] text-muted-foreground">{group.lede}</p>
                            </div>
                            <RecordTable
                                head={
                                    <>
                                        <Th className="w-[72px]">Type</Th>
                                        <Th className="w-[200px]">Name</Th>
                                        <Th>Content</Th>
                                        <Th className="w-[64px] text-right">TTL</Th>
                                        <Th className="w-[44px]">
                                            <span className="sr-only">Copy</span>
                                        </Th>
                                    </>
                                }
                            >
                                {inGroup.map((record) => (
                                    <tr key={`${record.type}-${record.host}`} className="border-b last:border-b-0">
                                        <Td>
                                            <TypeTag type={record.type} />
                                        </Td>
                                        <Td className="font-mono text-[13px] font-medium break-all">{record.host}</Td>
                                        <Td>
                                            <div className="flex flex-col gap-1.5">
                                                <code className="font-mono text-[13px] leading-5 break-all">
                                                    {record.value}
                                                </code>
                                                <p className="text-[12.5px] text-muted-foreground">
                                                    {why(record, domain)}
                                                </p>
                                            </div>
                                        </Td>
                                        <Td className="text-right text-[13px] text-muted-foreground tabular-nums">
                                            {record.ttl}
                                        </Td>
                                        <Td className="py-2">
                                            <CopyButton
                                                text={record.value}
                                                accessibleName={`Copy the ${record.type} value for ${record.host}`}
                                            />
                                        </Td>
                                    </tr>
                                ))}
                            </RecordTable>
                        </section>
                    );
                })}
                {reverseDns?.publicIp && (
                    <p className="max-w-[600px] text-[13px] text-muted-foreground">
                        <span className="font-medium text-foreground">Reverse DNS is set once per server.</span> It maps{' '}
                        <span className="font-mono">{reverseDns.publicIp}</span> to{' '}
                        <span className="font-mono">{reverseDns.hostname}</span>
                        {reverseDns.provider ? ` in the ${reverseDns.provider} console` : ' at your server host'}, so
                        there is nothing to add for this domain.
                    </p>
                )}
                <div className="flex justify-between gap-2 border-t pt-4">
                    <Button variant="outline" asChild>
                        <Link href="/domains">Back to domains</Link>
                    </Button>
                    <Button asChild>
                        <Link href={`/domains/${domain}/verify`}>I've added them, verify</Link>
                    </Button>
                </div>
            </div>
        </AppLayout>
    );
}
