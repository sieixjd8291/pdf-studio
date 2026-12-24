interface R2HTTPMetadata {
  contentType?: string;
  cacheControl?: string;
}

interface R2Object {
  key: string;
  size: number;
  etag: string;
  httpEtag: string;
  httpMetadata?: R2HTTPMetadata;
}

interface R2ObjectBody extends R2Object {
  body: ReadableStream;
}

interface R2PutOptions {
  httpMetadata?: R2HTTPMetadata;
}

interface R2Bucket {
  head(key: string): Promise<R2Object | null>;
  get(key: string): Promise<R2ObjectBody | null>;
  put(
    key: string,
    value: ReadableStream | ArrayBuffer | ArrayBufferView | string | Blob | null,
    options?: R2PutOptions,
  ): Promise<R2Object | null>;
}

interface Env {
  CHUNKS_BUCKET: R2Bucket;
  SUPABASE_URL?: string;
  SUPABASE_JWT_SECRET?: string;
  ALLOWED_ORIGINS?: string;
}

interface JwtHeader {
  alg?: string;
  kid?: string;
  typ?: string;
}

interface JwtPayload {
  sub?: string;
  exp?: number;
  aud?: string | string[];
  iss?: string;
}

interface JwkKey extends JsonWebKey {
  kid?: string;
  alg?: string;
  use?: string;
}

interface JwksResponse {
  keys?: JwkKey[];
}

const UID_RE = /^[A-Za-z0-9_-]{1,256}$/;
const PAGE_PATH_RE = /^wb_v2\/pages\/[A-Za-z0-9_-]{1,256}-[A-Za-z0-9_-]{16,128}\.bin\.gz$/;
const ASSET_PATH_RE = /^wb_v2\/assets\/[A-Za-z0-9_-]{16,128}\.bin$/;
const MANIFEST_PATH = "wb_v2/manifest.json.gz";

const JWKS_TTL_MS = 10 * 60 * 1000;
let cachedJwks: { url: string; fetchedAt: number; keys: JwkKey[] } | null = null;

function isAllowedChunkPath(path: string): boolean {
  if (!path || path.includes("..") || path.includes("\\") || path.startsWith("/")) {
    return false;
  }
  return path === MANIFEST_PATH || PAGE_PATH_RE.test(path) || ASSET_PATH_RE.test(path);
}

function isImmutablePath(path: string): boolean {
  return path.startsWith("wb_v2/pages/") || path.startsWith("wb_v2/assets/");
}

function resolveAllowedOrigin(request: Request, env: Env): string {
  const reqOrigin = request.headers.get("Origin");
  const raw = (env.ALLOWED_ORIGINS || "*").trim();
  if (!raw || raw === "*") {
    return "*";
  }
  const allowed = raw
    .split(",")
    .map((s) => s.trim().replace(/\/+$/, ""))
    .filter(Boolean);
  if (reqOrigin && allowed.includes(reqOrigin.replace(/\/+$/, ""))) {
    return reqOrigin;
  }
  return allowed[0] || "*";
}

function corsHeaders(request: Request, env: Env, extra?: Record<string, string>): Headers {
  const headers = new Headers(extra);
  const origin = resolveAllowedOrigin(request, env);
  headers.set("Access-Control-Allow-Origin", origin);
  if (origin !== "*") {
    headers.set("Vary", "Origin");
  }
  headers.set("Access-Control-Allow-Methods", "GET, HEAD, POST, PUT, OPTIONS");
  headers.set(
    "Access-Control-Allow-Headers",
    "Authorization, Content-Type, If-None-Match, X-Upsert, Cache-Control",
  );
  headers.set("Access-Control-Expose-Headers", "ETag");
  headers.set("Access-Control-Max-Age", "86400");
  return headers;
}

function jsonResponse(
  request: Request,
  env: Env,
  status: number,
  body: Record<string, unknown>,
  extra?: Record<string, string>,
): Response {
  const headers = corsHeaders(request, env, {
    "Content-Type": "application/json; charset=utf-8",
    ...extra,
  });
  return new Response(JSON.stringify(body), { status, headers });
}

function normalizeEtag(tag: string): string {
  let s = tag.trim();
  if (s.startsWith("W/") || s.startsWith("w/")) {
    s = s.slice(2).trim();
  }
  if (s.length >= 2 && s.startsWith('"') && s.endsWith('"')) {
    s = s.slice(1, -1);
  }
  return s;
}

function formatHttpEtag(obj: R2Object): string {
  const raw = obj.httpEtag || obj.etag;
  if (!raw) return "";
  const cleaned = normalizeEtag(raw);
  return cleaned ? `"${cleaned}"` : "";
}

function etagMatchesHeader(ifNoneMatch: string | null, obj: R2Object): boolean {
  if (!ifNoneMatch) return false;
  const trimmed = ifNoneMatch.trim();
  if (!trimmed) return false;
  if (trimmed === "*") return true;
  const target = normalizeEtag(obj.httpEtag || obj.etag);
  if (!target) return false;
  return trimmed
    .split(",")
    .some((candidate) => normalizeEtag(candidate) === target);
}

function base64UrlToBytes(input: string): Uint8Array {
  const padLen = (4 - (input.length % 4)) % 4;
  const base64 = input.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat(padLen);
  const binary = atob(base64);
  const out = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    out[i] = binary.charCodeAt(i);
  }
  return out;
}

function decodeJsonSegment<T>(segment: string): T | null {
  try {
    const bytes = base64UrlToBytes(segment);
    return JSON.parse(new TextDecoder().decode(bytes)) as T;
  } catch {
    return null;
  }
}

async function fetchSupabaseJwks(supabaseUrl: string, forceRefresh: boolean): Promise<JwkKey[]> {
  const cleanUrl = supabaseUrl.trim().replace(/\/+$/, "");
  const jwksUrl = `${cleanUrl}/auth/v1/.well-known/jwks.json`;
  const now = Date.now();
  if (
    !forceRefresh &&
    cachedJwks &&
    cachedJwks.url === jwksUrl &&
    now - cachedJwks.fetchedAt < JWKS_TTL_MS
  ) {
    return cachedJwks.keys;
  }
  const resp = await fetch(jwksUrl, {
    headers: { Accept: "application/json" },
  });
  if (!resp.ok) {
    throw new Error(`JWKS fetch failed (${resp.status})`);
  }
  const data = (await resp.json()) as JwksResponse;
  const keys = Array.isArray(data.keys) ? data.keys : [];
  cachedJwks = { url: jwksUrl, fetchedAt: now, keys };
  return keys;
}

function jwkAlgorithmParams(alg: string): {
  importAlg: EcKeyImportParams | RsaHashedImportParams;
  verifyAlg: EcdsaParams | AlgorithmIdentifier;
} | null {
  switch (alg) {
    case "ES256":
      return {
        importAlg: { name: "ECDSA", namedCurve: "P-256" },
        verifyAlg: { name: "ECDSA", hash: "SHA-256" },
      };
    case "ES384":
      return {
        importAlg: { name: "ECDSA", namedCurve: "P-384" },
        verifyAlg: { name: "ECDSA", hash: "SHA-384" },
      };
    case "ES512":
      return {
        importAlg: { name: "ECDSA", namedCurve: "P-521" },
        verifyAlg: { name: "ECDSA", hash: "SHA-512" },
      };
    case "RS256":
      return {
        importAlg: { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" },
        verifyAlg: "RSASSA-PKCS1-v1_5",
      };
    case "RS384":
      return {
        importAlg: { name: "RSASSA-PKCS1-v1_5", hash: "SHA-384" },
        verifyAlg: "RSASSA-PKCS1-v1_5",
      };
    case "RS512":
      return {
        importAlg: { name: "RSASSA-PKCS1-v1_5", hash: "SHA-512" },
        verifyAlg: "RSASSA-PKCS1-v1_5",
      };
    default:
      return null;
  }
}

async function verifyHs256(
  signingInput: Uint8Array,
  signature: Uint8Array,
  secret: string,
): Promise<boolean> {
  const key = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["verify"],
  );
  return crypto.subtle.verify("HMAC", key, signature, signingInput);
}

async function verifyJwksSignature(
  alg: string,
  kid: string | undefined,
  signingInput: Uint8Array,
  signature: Uint8Array,
  supabaseUrl: string,
): Promise<boolean> {
  const params = jwkAlgorithmParams(alg);
  if (!params) return false;

  for (let attempt = 0; attempt < 2; attempt++) {
    const keys = await fetchSupabaseJwks(supabaseUrl, attempt === 1);
    const candidates = kid
      ? keys.filter((k) => k.kid === kid)
      : keys.filter((k) => !k.alg || k.alg === alg);

    if (candidates.length === 0) {
      if (attempt === 0) continue;
      return false;
    }

    for (const jwk of candidates) {
      try {
        const cryptoKey = await crypto.subtle.importKey(
          "jwk",
          jwk,
          params.importAlg,
          false,
          ["verify"],
        );
        const ok = await crypto.subtle.verify(
          params.verifyAlg,
          cryptoKey,
          signature,
          signingInput,
        );
        if (ok) return true;
      } catch {
        // Try next candidate key if curve/key-type doesn't match
      }
    }
    return false;
  }
  return false;
}

async function verifySupabaseJwt(token: string, env: Env): Promise<JwtPayload | null> {
  const parts = token.split(".");
  if (parts.length !== 3) return null;
  const [headerB64, payloadB64, sigB64] = parts;

  const header = decodeJsonSegment<JwtHeader>(headerB64);
  const payload = decodeJsonSegment<JwtPayload>(payloadB64);
  if (!header?.alg || !payload?.sub || typeof payload.sub !== "string") {
    return null;
  }

  const nowSec = Math.floor(Date.now() / 1000);
  if (typeof payload.exp !== "number" || nowSec >= payload.exp) {
    return null;
  }

  const signingInput = new TextEncoder().encode(`${headerB64}.${payloadB64}`);
  let signature: Uint8Array;
  try {
    signature = base64UrlToBytes(sigB64);
  } catch {
    return null;
  }

  if (header.alg === "HS256") {
    const secret = env.SUPABASE_JWT_SECRET?.trim();
    if (!secret) return null;
    const ok = await verifyHs256(signingInput, signature, secret);
    return ok ? payload : null;
  }

  const supabaseUrl = env.SUPABASE_URL?.trim();
  if (!supabaseUrl) return null;
  try {
    const ok = await verifyJwksSignature(
      header.alg,
      header.kid,
      signingInput,
      signature,
      supabaseUrl,
    );
    return ok ? payload : null;
  } catch {
    return null;
  }
}

function parseWorkspaceRoute(pathname: string): { uid: string; path: string } | null {
  const prefix = "/workspaces/";
  if (!pathname.startsWith(prefix)) return null;
  const rest = pathname.slice(prefix.length);
  const slashIdx = rest.indexOf("/");
  if (slashIdx <= 0) return null;
  const uid = decodeURIComponent(rest.slice(0, slashIdx));
  const path = decodeURIComponent(rest.slice(slashIdx + 1));
  if (!UID_RE.test(uid) || !isAllowedChunkPath(path)) {
    return null;
  }
  return { uid, path };
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const method = request.method.toUpperCase();
    if (method === "OPTIONS") {
      return new Response(null, { status: 204, headers: corsHeaders(request, env) });
    }

    if (method !== "GET" && method !== "HEAD" && method !== "PUT" && method !== "POST") {
      return jsonResponse(request, env, 405, { error: "Method not allowed" });
    }

    const url = new URL(request.url);
    const parsed = parseWorkspaceRoute(url.pathname);
    if (!parsed) {
      return jsonResponse(request, env, 400, { error: "Invalid workspace chunk path" });
    }

    const authHeader = request.headers.get("Authorization") || "";
    const match = authHeader.match(/^Bearer\s+(.+)$/i);
    if (!match) {
      return jsonResponse(request, env, 401, { error: "Missing bearer token" });
    }

    const claims = await verifySupabaseJwt(match[1].trim(), env);
    if (!claims?.sub) {
      return jsonResponse(request, env, 401, { error: "Invalid or expired token" });
    }
    if (claims.sub !== parsed.uid) {
      return jsonResponse(request, env, 403, { error: "Forbidden workspace access" });
    }

    const objectKey = `workspaces/${parsed.uid}/${parsed.path}`;
    const immutable = isImmutablePath(parsed.path);
    const cacheControl = immutable ? "public, max-age=31536000, immutable" : "no-cache";

    if (method === "HEAD") {
      const head = await env.CHUNKS_BUCKET.head(objectKey);
      if (!head) {
        return new Response(null, { status: 404, headers: corsHeaders(request, env) });
      }
      const etag = formatHttpEtag(head);
      const headers = corsHeaders(request, env, {
        "Content-Type": head.httpMetadata?.contentType || "application/octet-stream",
        "Cache-Control": cacheControl,
        "Content-Length": String(head.size),
      });
      if (etag) headers.set("ETag", etag);
      return new Response(null, { status: 200, headers });
    }

    if (method === "GET") {
      const obj = await env.CHUNKS_BUCKET.get(objectKey);
      if (!obj) {
        return jsonResponse(request, env, 404, { error: "Not found" });
      }
      const etag = formatHttpEtag(obj);
      if (etagMatchesHeader(request.headers.get("If-None-Match"), obj)) {
        const headers = corsHeaders(request, env, { "Cache-Control": cacheControl });
        if (etag) headers.set("ETag", etag);
        return new Response(null, { status: 304, headers });
      }
      const defaultCt = parsed.path.endsWith(".gz")
        ? "application/gzip"
        : "application/octet-stream";
      const headers = corsHeaders(request, env, {
        "Content-Type": obj.httpMetadata?.contentType || defaultCt,
        "Cache-Control": cacheControl,
      });
      if (etag) headers.set("ETag", etag);
      return new Response(obj.body, { status: 200, headers });
    }

    const contentType =
      request.headers.get("Content-Type")?.trim() ||
      (parsed.path.endsWith(".gz") ? "application/gzip" : "application/octet-stream");
    const stored = await env.CHUNKS_BUCKET.put(objectKey, request.body, {
      httpMetadata: {
        contentType,
        cacheControl,
      },
    });
    if (!stored) {
      return jsonResponse(request, env, 500, { error: "Failed to store chunk" });
    }
    const etag = formatHttpEtag(stored);
    return jsonResponse(
      request,
      env,
      200,
      { ok: true, key: objectKey, etag },
      etag ? { ETag: etag } : undefined,
    );
  },
};
