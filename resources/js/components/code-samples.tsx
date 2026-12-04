import { useState } from 'react';

import { CopyButton } from '@/components/copy-button';
import { cn } from '@/lib/utils';

interface Settings {
    host: string;
    login: string;
    from: string;
    name: string;
    apiUrl: string;
}

/** Inside a single-quoted shell string. */
function shellQuoted(value: string): string {
    return value.replaceAll("'", "'\\''");
}

/** Inside a single-quoted JavaScript, Python or PHP string. */
function quoted(value: string): string {
    return value.replaceAll('\\', '\\\\').replaceAll("'", "\\'");
}

const SAMPLES: { id: string; label: string; code: (s: Settings) => string }[] = [
    {
        id: 'laravel',
        label: 'Laravel .env',
        code: (s) => `MAIL_MAILER=smtp
MAIL_HOST=${s.host}
MAIL_PORT=587
MAIL_USERNAME=${s.login}
# The SMTP password from when you created or last rotated this sender
MAIL_PASSWORD=
MAIL_ENCRYPTION=tls
MAIL_FROM_ADDRESS=${s.from}
MAIL_FROM_NAME="${s.name.replaceAll('"', '\\"')}"`,
    },
    {
        id: 'node',
        label: 'Node',
        code: (s) => `import nodemailer from 'nodemailer';

const transporter = nodemailer.createTransport({
    host: '${s.host}',
    port: 587,
    requireTLS: true,
    auth: { user: '${s.login}', pass: process.env.STAMBA_SMTP_PASSWORD },
});

await transporter.sendMail({
    from: { name: '${quoted(s.name)}', address: '${s.from}' },
    to: 'customer@example.com',
    subject: 'Your order is ready',
    text: 'Collect it from 9am.',
});`,
    },
    {
        id: 'python',
        label: 'Python',
        code: (s) => `import os
import smtplib
from email.message import EmailMessage
from email.utils import formataddr

message = EmailMessage()
message["From"] = formataddr(('${quoted(s.name)}', '${s.from}'))
message["To"] = "customer@example.com"
message["Subject"] = "Your order is ready"
message.set_content("Collect it from 9am.")

with smtplib.SMTP("${s.host}", 587) as smtp:
    smtp.starttls()
    smtp.login("${s.login}", os.environ["STAMBA_SMTP_PASSWORD"])
    smtp.send_message(message)`,
    },
    {
        id: 'php',
        label: 'PHP',
        code: (s) => `use PHPMailer\\PHPMailer\\PHPMailer;

$mail = new PHPMailer(true);
$mail->isSMTP();
$mail->Host = '${s.host}';
$mail->Port = 587;
$mail->SMTPSecure = PHPMailer::ENCRYPTION_STARTTLS;
$mail->SMTPAuth = true;
$mail->Username = '${s.login}';
$mail->Password = getenv('STAMBA_SMTP_PASSWORD');

$mail->setFrom('${s.from}', '${quoted(s.name)}');
$mail->addAddress('customer@example.com');
$mail->Subject = 'Your order is ready';
$mail->Body = 'Collect it from 9am.';
$mail->send();`,
    },
    {
        id: 'curl',
        label: 'curl (API)',
        code: (s) => `curl ${s.apiUrl} \\
  -H "Authorization: Bearer $STAMBA_API_KEY" \\
  -H "Content-Type: application/json" \\
  -d '${shellQuoted(
      JSON.stringify({
          from: `${s.name} <${s.from}>`,
          to: ['customer@example.com'],
          subject: 'Your order is ready',
          text: 'Collect it from 9am.',
      }),
  )}'`,
    },
];

export function CodeSamples(settings: Settings) {
    const [current, setCurrent] = useState(SAMPLES[0].id);
    const sample = SAMPLES.find((s) => s.id === current) ?? SAMPLES[0];
    const code = sample.code(settings);

    return (
        <section className="flex flex-col gap-3">
            <div>
                <h2 className="text-[15px] font-semibold">Connect your app</h2>
                <p className="text-[13px] text-muted-foreground">
                    Keep the password in <span className="font-mono">STAMBA_SMTP_PASSWORD</span> and the API key in{' '}
                    <span className="font-mono">STAMBA_API_KEY</span>, not in your code.
                </p>
            </div>
            <div className="overflow-hidden rounded-lg border bg-card">
                <div role="tablist" aria-label="Code samples" className="flex flex-wrap gap-1 border-b px-2 py-1.5">
                    {SAMPLES.map((s) => (
                        <button
                            key={s.id}
                            type="button"
                            role="tab"
                            id={`sample-tab-${s.id}`}
                            aria-selected={s.id === current}
                            aria-controls="sample-panel"
                            onClick={() => setCurrent(s.id)}
                            className={cn(
                                'h-[30px] rounded-md px-2.5 text-[13px] text-muted-foreground hover:text-foreground',
                                s.id === current && 'bg-muted font-medium text-foreground',
                            )}
                        >
                            {s.label}
                        </button>
                    ))}
                </div>
                <div id="sample-panel" role="tabpanel" aria-labelledby={`sample-tab-${current}`} className="relative">
                    <CopyButton
                        text={code}
                        accessibleName={`Copy the ${sample.label} sample`}
                        className="absolute top-2 right-2"
                    />
                    <pre className="overflow-x-auto px-4 py-3 pr-12 font-mono text-[12.5px] leading-relaxed">
                        <code>{code}</code>
                    </pre>
                </div>
            </div>
        </section>
    );
}
