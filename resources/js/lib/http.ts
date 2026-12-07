/** The CSRF token the server keeps in the XSRF-TOKEN cookie, as Axios and Inertia send it. */
function xsrfToken(): string {
    const cookie = document.cookie.split('; ').find((part) => part.startsWith('XSRF-TOKEN='));

    return cookie ? decodeURIComponent(cookie.slice('XSRF-TOKEN='.length)) : '';
}

/** A helper request the server refused or failed, with what it said and the ID that finds its log lines. */
export class RequestFailed extends Error {
    constructor(
        readonly status: number,
        message: string,
        readonly requestId: string | null,
    ) {
        super(message);
        this.name = 'RequestFailed';
    }

    /** For an inline error: the server's message, and the request ID for a failure. */
    explain(fallback: string): string {
        const said = this.status >= 500 || !this.message ? fallback : this.message;
        return this.requestId && this.status >= 500 ? `${said} (request ID ${this.requestId})` : said;
    }
}

async function answer<T>(response: Response): Promise<T> {
    if (!response.ok) {
        const body = (await response.json().catch(() => null)) as { message?: string } | null;
        throw new RequestFailed(response.status, body?.message ?? '', response.headers.get('x-request-id'));
    }

    return (await response.json()) as T;
}

/** What to show for a failed helper request: the server's words when it gave a reason. */
export function explain(error: unknown, fallback: string): string {
    return error instanceof RequestFailed ? error.explain(fallback) : fallback;
}

/** A JSON POST for small helper endpoints that are not page visits. */
export async function postJson<T>(url: string): Promise<T> {
    return answer<T>(
        await fetch(url, {
            method: 'POST',
            headers: { Accept: 'application/json', 'X-XSRF-TOKEN': xsrfToken() },
        }),
    );
}

/** A JSON GET for small helper endpoints that are not page visits. */
export async function getJson<T>(url: string): Promise<T> {
    return answer<T>(await fetch(url, { headers: { Accept: 'application/json' } }));
}
