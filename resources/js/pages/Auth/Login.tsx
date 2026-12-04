import { Form } from '@inertiajs/react';

import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import AuthLayout, { CardHeading, FieldError } from '@/layouts/AuthLayout';

export default function Login() {
    return (
        <AuthLayout title="Sign in" footer="5 wrong passwords per email and IP lock sign-in for a minute.">
            <CardHeading
                title="Sign in to Stamba"
                description="Use your dashboard login. It is separate from your mailbox password."
            />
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
                            <Label htmlFor="password">Password</Label>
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
