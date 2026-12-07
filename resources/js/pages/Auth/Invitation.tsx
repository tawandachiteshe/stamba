import { Form, Link } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout, { CardHeading, FieldError } from '@/layouts/AuthLayout';

interface Props {
    valid: boolean;
    name: string | null;
    email: string | null;
    admin: boolean;
    minLength: number;
}

export default function Invitation({ valid, name, email, admin, minLength }: Props) {
    if (!valid || !email) {
        return (
            <AuthLayout title="Invitation">
                <CardHeading
                    title="This invitation link no longer works"
                    description="It was used already, replaced by a newer one, or is more than 7 days old. Ask whoever invited you to send a new one."
                />
                <Button asChild variant="outline">
                    <Link href="/login">Go to sign in</Link>
                </Button>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout
            title="Choose your password"
            footer={admin ? 'Admins turn on two-step sign-in next, with an authenticator app.' : undefined}
        >
            <CardHeading
                title={`Welcome, ${name}`}
                description="Choose the password for your dashboard login. It is separate from any mailbox password."
            />
            <Form method="post" action={window.location.pathname} className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="email">Email</Label>
                            <Input id="email" value={email} readOnly autoComplete="username" className="font-mono" />
                        </div>
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="password">Password</Label>
                            <Input
                                id="password"
                                name="password"
                                type="password"
                                autoComplete="new-password"
                                minLength={minLength}
                                required
                                autoFocus
                                aria-invalid={errors.password ? true : undefined}
                            />
                            <p className="text-xs text-muted-foreground">At least {minLength} characters.</p>
                        </div>
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="password_confirmation">Type it again</Label>
                            <Input
                                id="password_confirmation"
                                name="password_confirmation"
                                type="password"
                                autoComplete="new-password"
                                required
                            />
                        </div>
                        <FieldError message={errors.password ?? errors.password_confirmation} />
                        <Button type="submit" disabled={processing}>
                            Save password and sign in
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
