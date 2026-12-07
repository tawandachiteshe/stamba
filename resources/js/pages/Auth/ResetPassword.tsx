import { Form, Link } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout, { CardHeading, FieldError } from '@/layouts/AuthLayout';

interface Props {
    valid: boolean;
    token: string;
    email: string;
    minLength: number;
    validMinutes: number;
}

export default function ResetPassword({ valid, token, email, minLength, validMinutes }: Props) {
    if (!valid) {
        return (
            <AuthLayout title="Reset password">
                <CardHeading
                    title="This reset link no longer works"
                    description={`It was used already, replaced by a newer one, or is more than ${validMinutes} minutes old.`}
                />
                <Button asChild>
                    <Link href="/forgot-password">Send a new link</Link>
                </Button>
            </AuthLayout>
        );
    }

    return (
        <AuthLayout title="Choose a new password">
            <CardHeading
                title="Choose a new password"
                description="You'll sign in with it next. Two-step sign-in, if it's on, still asks for a code."
            />
            <Form action="/reset-password" method="post" className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        <input type="hidden" name="token" value={token} />
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="email">Email</Label>
                            <Input
                                id="email"
                                name="email"
                                value={email}
                                readOnly
                                autoComplete="username"
                                className="font-mono"
                            />
                        </div>
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="password">New password</Label>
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
                        <FieldError message={errors.email ?? errors.password ?? errors.password_confirmation} />
                        <Button type="submit" disabled={processing}>
                            Save new password
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
