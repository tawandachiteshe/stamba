export type Role = 'admin' | 'domain_owner';

export interface SignedInUser {
    name: string;
    email: string;
    role: Role;
    twoFactorEnabled: boolean;
}

export interface ServerSummary {
    hostname: string;
    publicIp: string | null;
    provider: string | null;
}

/** Props every page receives from HandleInertiaRequests::share. */
export interface SharedProps {
    [key: string]: unknown;
    name: string;
    user: SignedInUser | null;
    /** Admins only. */
    server: ServerSummary | null;
    /** Domain owners only: the domains they manage. */
    ownedDomains: string[];
    /** The user's mail-server changes still running, followed in a toast. */
    pendingJobs: number[];
    /** This response's X-Request-Id, which finds its log lines. */
    requestId: string | null;
}
