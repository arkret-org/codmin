#!/bin/sh
set -eu

COLAND_URL="${COLAND_URL:-}"
COAUTH_URL="${COAUTH_URL:-}"
COAUTH_PUBLIC_URL="${COAUTH_PUBLIC_URL:-}"
CODMIN_TELEMETRY_ENDPOINT="${CODMIN_TELEMETRY_ENDPOINT:-}"
CODMIN_PORT="${CODMIN_PORT:-80}"
CODMIN_OAUTH_CLIENT_ID="${CODMIN_OAUTH_CLIENT_ID:-01GFWR28C4KNE04WG3HKXB7C9R}"
CODMIN_UPSTREAM_CA_FILE="${CODMIN_UPSTREAM_CA_FILE:-/etc/ssl/certs/ca-certificates.crt}"

# Only HTTP origins can enter proxy_pass. A URI would change path mapping.
validate_origin() {
    jq -en --arg origin "$1" '
        $origin | capture("\\Ahttps?://(?:[A-Za-z0-9_][A-Za-z0-9._-]*|\\[[0-9a-fA-F:]+\\])(?::(?<port>[0-9]{1,5}))?\\z")
        | (.port // "80" | tonumber) | . >= 1 and . <= 65535
    ' >/dev/null || { echo "Invalid $2 origin" >&2; exit 1; }
}

COLAND_URL="${COLAND_URL%/}"
COAUTH_URL="${COAUTH_URL%/}"
validate_origin "$COLAND_URL" COLAND_URL
COAUTH_PUBLIC_URL="${COAUTH_PUBLIC_URL%/}"
if [ -n "$COAUTH_PUBLIC_URL" ]; then
    validate_origin "$COAUTH_PUBLIC_URL" COAUTH_PUBLIC_URL
    case "$COAUTH_PUBLIC_URL" in
        https://*|http://localhost|http://localhost:*|http://127.0.0.1|http://127.0.0.1:*|http://\[::1\]|http://\[::1\]:*) ;;
        *) echo "COAUTH_PUBLIC_URL requires HTTPS outside loopback" >&2; exit 1 ;;
    esac
fi
if [ -n "$COAUTH_URL" ]; then
    validate_origin "$COAUTH_URL" COAUTH_URL
fi
case "$CODMIN_PORT" in
    ''|*[!0-9]*|0*) echo "Invalid CODMIN_PORT" >&2; exit 1 ;;
esac
[ "$CODMIN_PORT" -le 65535 ] || { echo "Invalid CODMIN_PORT" >&2; exit 1; }
case "$CODMIN_UPSTREAM_CA_FILE" in
    /*[!A-Za-z0-9_./-]*|[!/]*) echo "Invalid CODMIN_UPSTREAM_CA_FILE" >&2; exit 1 ;;
esac
[ -f "$CODMIN_UPSTREAM_CA_FILE" ] && [ -r "$CODMIN_UPSTREAM_CA_FILE" ] || {
    echo "Unreadable upstream CA file" >&2; exit 1
}

RESOLVERS="$(awk '$1 == "nameserver" {
    if ($2 ~ /^[0-9.]+$/) print $2
    else if ($2 ~ /^[0-9a-fA-F:]+$/) print "[" $2 "]"
}' /etc/resolv.conf | paste -sd ' ' -)"
[ -n "$RESOLVERS" ] || { echo "No DNS resolver configured" >&2; exit 1; }

jq -n --arg issuer "$COAUTH_PUBLIC_URL" --arg endpoint "$CODMIN_TELEMETRY_ENDPOINT" \
    --arg client "$CODMIN_OAUTH_CLIENT_ID" \
    '{coauth_public_url:$issuer, telemetry_endpoint:$endpoint, oauth_client_id:$client}' \
    > /runtime/config.json

cat > /etc/nginx/conf.d/default.conf <<EOF
map \$http_accept_encoding \$codmin_br_suffix {
    default "";
    "~*(?:^|,)\\s*br\\s*(?:,|\$)" ".br";
}
map \$uri \$codmin_encoding {
    default "";
    /pkg/codmin_bg.wasm.br br;
}
map \$uri \$codmin_vary {
    default "";
    /pkg/codmin_bg.wasm "Accept-Encoding";
    /pkg/codmin_bg.wasm.br "Accept-Encoding";
}
map \$uri \$codmin_cache {
    /pkg/codmin_bg.wasm.br "no-cache";
    default "";
    /config.json "no-store";
    /index.html "no-store";
    ~*\.(wasm|js|css|png|jpg|ico|svg)\$ "no-cache";
}
server {
    resolver ${RESOLVERS} valid=30s;
    set \$coland_backend ${COLAND_URL};
    proxy_set_header Host \$host;
    proxy_set_header X-Real-IP \$remote_addr;
    proxy_set_header X-Forwarded-For \$proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto \$scheme;
    proxy_set_header X-Forwarded-Host \$host;
    add_header Cache-Control \$codmin_cache always;
    add_header Content-Encoding \$codmin_encoding;
    add_header Vary \$codmin_vary;
    listen ${CODMIN_PORT};
    server_name _;
    root /usr/share/nginx/html;
    index index.html;

    # Validate HTTPS upstreams against the system CA bundle or an explicit
    # deployment CA. SNI and hostname verification remain enabled.
    proxy_ssl_verify on;
    proxy_ssl_server_name on;
    proxy_ssl_trusted_certificate ${CODMIN_UPSTREAM_CA_FILE};

    gzip on;
    gzip_vary on;
    gzip_min_length 1024;
    gzip_types application/wasm application/javascript text/css application/json image/svg+xml;

    # Hardening headers. CSP intentionally omits 'unsafe-inline' on
    # script-src; 'wasm-unsafe-eval' is required for the Glory WASM
    # bundle. Adjust connect-src if the deployment fronts additional
    # services beyond the same-origin proxy paths below.
    add_header Content-Security-Policy "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'; object-src 'none'; upgrade-insecure-requests" always;
    add_header Strict-Transport-Security "max-age=63072000; includeSubDomains; preload" always;
    add_header X-Content-Type-Options "nosniff" always;
    add_header X-Frame-Options "DENY" always;
    add_header Referrer-Policy "no-referrer" always;
    add_header Permissions-Policy "geolocation=(), microphone=(), camera=(), payment=()" always;

    location = /config.json {
        alias /runtime/config.json;
    }

    location = /healthz {
        access_log off;
        if (!-f /runtime/config.json) { return 503; }
EOF
(
    cd /usr/share/nginx/html
    test -s startup.sha256
    sha256sum -c startup.sha256 >/dev/null
    while read -r checksum asset; do
        case "$asset" in
            ''|/*|*..*|*[!A-Za-z0-9_./-]*) echo "Invalid asset path" >&2; exit 1 ;;
        esac
        printf '        if (!-f $document_root/%s) { return 503; }\n' "$asset"
    done < startup.sha256
) >> /etc/nginx/conf.d/default.conf
cat >> /etc/nginx/conf.d/default.conf <<EOF
        default_type text/plain;
        return 200 "ok\n";
    }

    location = /healthz/deep {
        access_log off;
        proxy_pass \$coland_backend/readyz;
        proxy_connect_timeout 2s;
        proxy_read_timeout 2s;
        proxy_intercept_errors on;
        error_page 301 302 303 307 308 400 401 403 404 429 500 502 503 504 =503 /healthz-upstream-down;
    }
    location = /healthz-upstream-down {
        internal;
        return 503 "upstream coland unavailable\n";
    }

    # Account logout ends the Station device session.
    location = /_arkret/gate/account/logout {
        if (\$http_x_arkret_request_id = "") { return 403; }
        proxy_pass \$coland_backend;
    }
    location = /oauth/callback { try_files /index.html =404; }
    location ^~ /_arkret/ { proxy_pass \$coland_backend; }
    location ^~ /_coland/ { proxy_pass \$coland_backend; }
    location = /_codmin/upstreams/coland/health { proxy_pass \$coland_backend/health; }
EOF

if [ -n "$COAUTH_URL" ]; then
    cat >> /etc/nginx/conf.d/default.conf <<EOF
    set \$coauth_backend ${COAUTH_URL};
    location = /_codmin/upstreams/coauth/health { proxy_pass \$coauth_backend/health; }
EOF
    action='proxy_pass $coauth_backend;'
else
    action='default_type application/problem+json; return 503 '\''{"title":"Account Authority unavailable","status":503}'\'';'
    echo "    location = /_codmin/upstreams/coauth/health { $action }" >> /etc/nginx/conf.d/default.conf
fi

printf '    location = /authorize { %s }\n' "$action" >> /etc/nginx/conf.d/default.conf
for route in /oauth/token /oauth/revoke /_coauth/account/auth/logout; do
    printf '    location = %s { if ($http_x_arkret_request_id = "") { return 403; } %s }\n' "$route" "$action" >> /etc/nginx/conf.d/default.conf
done
for route in /auth/ /_arkret/gate/account/ /_coauth/ /oauth/ /.well-known/; do
    printf '    location ^~ %s { %s }\n' "$route" "$action" >> /etc/nginx/conf.d/default.conf
done

cat >> /etc/nginx/conf.d/default.conf <<EOF
    location = /pkg/codmin_bg.wasm {
        types { }
        default_type application/wasm;
        gzip_comp_level 6;
        gzip_vary off;
        try_files \$uri\$codmin_br_suffix \$uri =404;
    }
    location ~* \.(wasm|js|css|png|jpg|ico|svg)$ {
        gzip_comp_level 6;
        etag on;
        try_files \$uri =404;
    }

    location / {
        try_files \$uri \$uri/ /index.html;
    }
}
EOF

nginx -t
exec nginx -g "daemon off;"
