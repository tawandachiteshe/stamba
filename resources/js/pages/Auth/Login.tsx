import { Form, Link, usePage } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout, { CardHeading, FieldError } from '@/layouts/AuthLayout';

export default function Login() {
    const status = usePage<{ status: string | null }>().props.status;

    return (
        <AuthLayout title="Sign in" footer="5 wrong passwords per email and IP lock sign-in for a minute.">
            <CardHeading
                title="Sign in to Stamba"
                description="Use your dashboard login. It is separate from your mailbox password."
            />
            {status && (
                <p role="status" className="rounded-md border bg-secondary px-3 py-2.5 text-[13px]">
                    {status}
                </p>
            )}
            <Form action="/login" method="post" resetOnError={['password']} className="flex flex-col gap-4">
                {({ errors, processing }) => (
                    <>
                        <div className="flex flex-col gap-1.5">
                            <Label htmlFor="email">Email</Label>
                            <Input
                                id="email"
                                name="email"
                                type="email"
                                autoComplete="username"
                                required
                                autoFocus
                                className="font-mono"
                                aria-invalid={errors.email ? true : undefined}
                            />
                        </div>
                        <div className="flex flex-col gap-1.5">
                            <div className="flex items-baseline justify-between">
                                <Label htmlFor="password">Password</Label>
                                <Link
                                    href="/forgot-password"
                                    className="text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
                                >
                                    Forgot password?
                                </Link>
                            </div>
                            <Input
                                id="password"
                                name="password"
                                type="password"
                                autoComplete="current-password"
                                required
                            />
                        </div>
                        <FieldError message={errors.email ?? errors.password} />
                        <div className="flex items-center gap-2">
                            <Checkbox id="remember" name="remember" value="true" />
                            <Label htmlFor="remember" className="font-normal">
                                Keep me signed in on this computer
                            </Label>
                        </div>
                        <Button type="submit" disabled={processing}>
                            Continue
                        </Button>
                    </>
                )}
            </Form>
        </AuthLayout>
    );
}
