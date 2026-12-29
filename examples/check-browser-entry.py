"""Check the browser-facing example container without session credentials."""
from http.client import HTTPConnection
import re


def request(path, method="GET", status=200, headers=None):
    connection = HTTPConnection("127.0.0.1", 58200, timeout=15)
    try:
        connection.request(method, path, headers=headers or {})
        response = connection.getresponse()
        if response.status != status:
            raise RuntimeError(f"{method} {path} returned {response.status}, expected {status}")
        return response.headers, response.read()
    finally:
        connection.close()


def main():
    assert request("/healthz")[1] == b"ok\n"
    request("/healthz", "HEAD")
    headers, index = request("/index.html")
    assert headers["Cache-Control"] == "no-store"
    assert request("/config.json")[0]["Cache-Control"] == "no-store"
    for path in ("/oauth/callback?code=fixture&state=test", "/authorized-view"):
        assert request(path)[1] == index, path
    assets = re.findall(r'"/([^"]+)[?]([0-9a-f]{16})"', index.decode())
    assert {name for name, _ in assets} == {"startup.css", "sapid.css", "app.css", "bootstrap.js"}
    assert len({digest for _, digest in assets}) == 1
    for name in [name for name, _ in assets] + ["pkg/codmin.js", "pkg/codmin_bg.wasm"]:
        headers, _ = request("/" + name + "?" + assets[0][1], "HEAD")
        assert headers["Cache-Control"] == "no-cache", name
        assert headers["ETag"] and headers["Content-Security-Policy"], name
    for encoding in ("br", "gzip", "identity"):
        headers, body = request("/pkg/codmin_bg.wasm", headers={"Accept-Encoding": encoding})
        assert headers.get("Content-Encoding", "identity") == encoding
        assert headers["Content-Type"] == "application/wasm"
        assert "Accept-Encoding" in headers.get_all("Vary", [])
        assert headers["Cache-Control"] == "no-cache" and body
    for path in ("/oauth/token", "/oauth/revoke", "/_coauth/account/auth/logout",
                 "/_arkret/gate/account/logout"):
        request(path, "POST", 403)


if __name__ == "__main__":
    main()
