# Protocol compatibility

A configuration is **healthy only after verified traffic**: IVM opens the
tunnel, sends an HTTPS request to a destination you control with a per-test
nonce, and checks the bound answer. Parsing or a handshake alone is never
reported as success, and a failed tunnel cannot fall back to a direct
connection.

Levels: recognized → parsed → validated → connection tested → end-to-end
verified. "Controlled" evidence = against independent servers (`shoes`
0.3.2) or, for WireGuard, a responder built from the same libraries on
loopback; "live" = real customer servers (none tested).

| ID | Family | Import | Engine | Verified variants (controlled) | Unsupported (explicit result) |
|----|--------|--------|--------|--------------------------------|-------------------------------|
| F01 | VLESS | URI, sing-box, Xray, Clash | shoes worker | TCP+TLS (REALITY and Vision accepted by the engine; not yet in the controlled set) | gRPC, XHTTP, H2, VLESS encryption |
| F02 | VMess | URI (v2rayN JSON), sing-box, Xray, Clash | shoes worker | TCP (aes-128-gcm), WebSocket (chacha20-poly1305) | alterId > 0 (legacy) |
| F03 | Trojan | URI, sing-box, Xray, Clash | shoes worker | TCP+TLS | gRPC |
| F04 | Shadowsocks | SIP002/legacy URI, sing-box, Xray, Clash | shoes worker | aes-256-gcm (2022 ciphers parsed; not in the controlled set) | plugins |
| F05 | Hysteria2 | URI, sing-box, Clash | IVM QUIC client | auth + TLS | obfuscation (salamander), port hopping |
| F06 | TUIC | URI, sing-box, Clash | IVM QUIC client | v5 | v4 (token) |
| F07 | WireGuard | URI, `.conf`, sing-box (outbound/endpoint), Xray, Clash | boringtun + smoltcp | handshake + in-tunnel HTTPS, PSK | WARP `reserved` bytes |
| F08 | SOCKS5 | URI, sing-box, Xray, Clash | shoes worker | user/password | SOCKS4/4a, SOCKS5 over TLS |
| F09 | HTTP(S) proxy | URI, sing-box, Xray, Clash | shoes worker | HTTP CONNECT with auth (HTTPS proxy parsed; not in the controlled set) | - |

Investigated, not implemented: Hysteria v1, AnyTLS, NaiveProxy, ShadowTLS,
Snell, OpenVPN and SSH profiles. They are reported as unsupported per
record; adding them needs a maintained client implementation to test with.

Import formats: subscription URL or pasted text; plain share links, standard
and URL-safe base64, sing-box JSON, Xray JSON, Clash and Clash Meta/Mihomo
YAML (aliases refused), WireGuard configuration files, mixed lists. Limits:
2 MiB feed, 512 KiB pasted text, 2000 records; duplicates merged by an
opaque identity; a failed refresh keeps the previous configuration set.

Negative paths covered by tests: wrong credentials, wrong keys/PSK, closed
port, unreachable peer, untrusted certificate, unsupported transport,
worker failure, wrong destination or missing nonce, deadline.
