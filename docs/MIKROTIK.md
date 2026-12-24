# MikroTik RouterOS

**Experimental.** Tested with a simulated router only, not yet with a real one.

IVM reads routers with RouterOS v6 and v7. It never changes them.

## Set up

Run these in the terminal of the router. Replace the words in capitals.

1. An account that may only read:

   ```
   /user group add name=ivm-read policy=read,api
   /user add name=ivm group=ivm-read address=IVM-SERVER-IP password=LONG-PASSWORD
   ```

2. A certificate for the encrypted API:

   ```
   /certificate add name=ivm-api common-name=ROUTER-ADDRESS days-valid=1825
   /certificate sign ivm-api
   /ip service set api-ssl certificate=ivm-api address=IVM-SERVER-IP/32 disabled=no
   ```

3. Export it, and download the `.crt` file under **Files**:

   ```
   /certificate export-certificate ivm-api type=pem
   ```

4. Allow TCP port 8729 from the IVM server only.
5. In IVM: **VPN Panels**, **Connect Panel**, type **MikroTik RouterOS**. Enter
   the address, the account and, under **Advanced**, the text of the
   certificate. A router with a publicly trusted certificate needs no text.

IVM accepts a certificate that the system trusts, the one you pasted, or one
issued by it. Verification cannot be turned off, and the plain API on port 8728
is not supported. A private router address needs your approval once.

## What is read

| Value | Command | If it is missing |
| --- | --- | --- |
| CPU, memory, storage, uptime, version | `/system/resource/print` | The reading fails |
| Name, model | `/system/identity/print`, `/system/routerboard/print` | Not available |
| Temperature | `/system/health/print` | Not available; many models have no sensor |
| Interfaces: state, traffic, speed, errors, drops | `/interface/print` | Not available |
| Which interface leads to the Internet | `/ip/route/print` | Traffic is not added up |
| VPN tunnels, WireGuard and IPsec peers | `/interface/print`, `/interface/wireguard/peers/print`, `/ip/ipsec/active-peers/print` | Not available; WireGuard needs v7 |
| PPP and Hotspot sessions | `/ppp/active/print`, `/ip/hotspot/active/print` | Not available |
| Response time of the API | Measured by IVM | |

A value that the router does not give is shown as **Not available**, never as
zero. Speed is the difference between two readings; after a restart or a counter
reset it starts again. IVM keeps up to 64 interfaces per reading and a history
for 16: those to the Internet first, then VPN connections and Ethernet ports.

A WireGuard peer without a handshake in the last three minutes is **Idle**.
WireGuard cannot tell a peer that is off from one that sends nothing.

IVM reports a router that cannot be read, a failed link to the Internet, a VPN
connection that was up and is down, and their recovery.

## Load on the router

One short connection per reading, every five minutes unless you change it, at
most 25 seconds and 4 MB. After failures IVM waits longer between attempts.

## What has been tested

| | RouterOS v6 | RouterOS v7 |
| --- | --- | --- |
| Mock router (answers written after MikroTik's documentation) | Yes | Yes |
| Laboratory: real RouterOS in a virtual machine | **No** | **No** |
| Real device | **No** | **No** |

The mock covers both sign-in methods, wrong password, missing permission,
missing packages, a wrong and a trusted private certificate, silence, broken and
endless answers, counter resets, a restart, link failure and recovery. A mock
only proves that IVM follows the documentation. Treat support as untested on
hardware until a reading of a real v6 and a real v7 router is recorded here.
