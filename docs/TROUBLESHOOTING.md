# Troubleshooting
| Symptom | Check |
|---------|-------|
| `ivm status` exits 4 (degraded) | `sudo ivm diagnose`; `journalctl -u ivm -n 50`. Stale data means the engine stopped collecting. |
| Web panel unreachable, HTTPS or certificate errors | `sudo ivm tls check` names the cause and the repair. See [HTTPS and certificates](#https-and-certificates). Also: the source must be inside `--allow`, and IVM does not change the firewall. |
| Forgot the PIN or locked out | `sudo ivm auth reset` clears budgets and sets a new PIN. |
| Certificate renewal failing | `sudo ivm tls check` shows the CA's last answer; HTTP-01 needs port 80 reachable; `sudo ivm tls rollback` restores the previous pair. |
| Panel shows "refused by IVM policy" | Its address is private or loopback: approve the range (`POST /api/v1/settings/internal-ranges`) only if it is yours. |
| Subscription tests "waiting" | Approve a test destination you control on the Subscriptions page. |
| Configuration "unsupported" | The variant is not testable (gRPC, Hysteria2 obfs, WARP reserved bytes…); it is never shown as healthy. |
| Telegram "conflict" | Another client or a webhook receives the bot's updates; IVM will not take it over. |
| Telegram unreachable | The server needs outbound HTTPS to api.telegram.org, or a [proxy](TELEGRAM.md#proxy). Messages stay queued for 24 h. |
| Server node paired but offline | On the node: `sudo ivm node status`, then `sudo ivm node logs`. `sudo ivm node repair` returns the pairing files to the service account and restarts it. |
| Node pairing: `cert_untrusted` | Create a new command on the Mother (Nodes › Connect node, or Reconnect on the node). See [Server nodes](#server-nodes). |
| Panel read "schema drift" or "unsupported version" | The panel's release answers differently from the documented contract IVM uses; report the panel name and version. |
| Panel shows a field as "not reported" | The panel or account does not expose it; IVM never substitutes zero. |
| WireGuard test "handshake failed" | Wrong keys or pre-shared key, UDP blocked, or the peer is down: there was no authenticated handshake response. |
| Dashboard shows "stale" or "offline" | The page lost the engine; it reconnects by itself. Check `systemctl status ivm`. |
| Upgrade stopped at "pre-upgrade backup" | Free disk space under `/var/lib/ivm`, then run the installer again. Nothing was changed. |

## HTTPS and certificates

```sh
sudo ivm tls check                  # what is wrong; changes nothing
sudo ivm tls acme --agree-tos       # request a Let's Encrypt certificate
sudo ivm tls renew --force          # renew the installed one now
sudo ivm tls lab                    # go back to this server's own certificate
```

* Let's Encrypt connects to port 80 of the panel's address, for IP addresses
  too. IVM opens the port only during a request and never stops another service.
  If a web server uses port 80, let it forward
  `/.well-known/acme-challenge/` to `127.0.0.1:8089` and add `--http-port 8089`.
* A domain needs an A record for this server. An AAAA record must also belong to
  this server; otherwise remove it, because it is tried first.
* While there is no trusted certificate, the panel uses this server's own one
  over HTTPS. Browsers warn, and the connection is still encrypted.

If no browser opens the panel over HTTPS, use the temporary access:

```sh
sudo ivm web http on                # on the server: one hour, 127.0.0.1 only
ssh -N -L 7781:127.0.0.1:7781 root@SERVER   # on your computer
sudo ivm web http off               # end it early
```

Then open the address printed by the first command. `--public` opens it to the
network **without encryption**: the login code can be read on the way. Use it
only if SSH tunnels are impossible, and run `sudo ivm auth reset` afterwards.

## Server nodes

A command from **Connect node** contains what the node needs to trust the
Mother's certificate at that moment. When the Mother gets a different
certificate (its own one replaced by Let's Encrypt, for example), create a new
command. Renewals do not need one.

1. On the Mother: `sudo ivm tls check`.
2. In the panel: Nodes › the node › **Reconnect** (keeps monitors and history),
   or **Connect node** for a new one.
3. On the node: run the copied command, then `sudo ivm node status`.

A failed pairing changes nothing on the node. The code is used up only by a
successful one.

## CI

Infrastructure versus application failures: a CI job that shows "not
started because of account payments" is a GitHub billing state, not a test
failure.
