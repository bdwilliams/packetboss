# Windows bandwidth attribution

Live → **PC bandwidth** shows adapter receive/send rates and expandable per-process TCP/UDP rows. Telemetry bookmarks store the adapter label and up to eight process rows per sample. The game PID is labeled; PacketBoss and the detected game are excluded from background candidates. No application is paused or stopped automatically.

## Measurement scopes

- **Adapter totals:** `GetBestInterfaceEx` selects the Windows route to 1.1.1.1, falling back to 2606:4700:4700::1111 when no IPv4 route is available. `GetIfEntry2` supplies cumulative received/sent octets for that adapter. Counter deltas use actual elapsed time, converted to decimal Mbps. VPN/interface changes and counter resets establish a new baseline rather than produce a spike.
- **Application rows:** an independently owned kernel-network ETW session records TCP/UDP send/receive events for IPv4 and IPv6. The event payload supplies PID and transfer size; event-header PID is not used for attribution. Only data-send/receive opcodes are counted; retransmit/control events are excluded. Loopback addresses are excluded.
- **Processes:** names are resolved from Windows process snapshots and creation times. New/reused/inaccessible PIDs remain labeled by PID when a name cannot safely cover the whole interval. Rows are sorted by combined receive/send rate, with up to eight shown on Live. Attribution buffers are bounded and drained each interval.
- **Speedtest reference:** download rate is compared with measured download capacity; upload rate uses measured upload capacity. If upload capacity was not measured, it is not inferred from download capacity. These are PC-traffic-to-speedtest comparisons, not measured WAN utilization.

Adapter counters include LAN/VPN traffic and framing/offload differences. App rows span adapters and use kernel TCP/UDP transfer sizes. They are not expected to sum exactly to the selected adapter, or to represent router/device/WAN usage. Delivery through ETW buffers adds latency and variation to approximately two-second app rates. Congestion requires supporting latency/loss evidence; a busy application is a candidate, not proof of cause. A game PID must be known before naming a background candidate.

## Availability and lifecycle

Adapter counters can work without elevation. Per-app ETW normally needs administrator permissions; the panel explains access failures and continues showing available adapter totals. No extra executable or driver is installed.

The collector runs on a background worker. It creates a uniquely named system-logger session with only network events enabled, consumes it in real time, and stops only its own session on normal shutdown. It never takes over another trace session. A force-killed/crashed process can leave an ETW session behind; normal Rust cleanup cannot guarantee recovery after forced termination.

ETW startup/consumer failures retry at 30-second intervals. Lost ETW events/buffers, counter overflow, or failed queries withhold app rates for the affected interval. Startup and no-attributable-traffic-yet are reported separately from measured idle. If the worker stops publishing for six seconds, totals and app rows expire. Unsupported platforms report unavailable rather than synthetic zeros. Router-device traffic and non-TCP/UDP protocols are not attributed.

## Windows acceptance checks

1. As administrator, start a sustained download and upload separately. Expand PC bandwidth and confirm nonzero rates appear under the owning application/PID. Compare adapter totals with Task Manager while allowing for different averaging windows/scopes.
2. Run a game and a background download. Confirm the game row is labeled and never suggested as the background application to pause. PacketBoss should not name itself as the candidate during its own speedtest.
3. Check asymmetric references, for example 1 Gbps download / 20 Mbps upload. An 18 Mbps upload is roughly 90% of the upload reference; high usage alone must not create an incident.
4. Exercise UDP, IPv6, multiple processes with the same name, process exit/restart, and a quick burst. Verify correct direction/PID and explicit unavailable names where needed.
5. Change NIC or VPN route; confirm adapter identity changes and the baseline warms up without an artificial spike. Check that saved bookmarks retain app rows and adapter scope.
6. Run without administrator permissions. Adapter totals should remain available where supported; per-app attribution should explain its missing permissions.
7. Run alongside PresentMon and Packet Monitor, then close PacketBoss normally. Verify only its own bandwidth trace is removed and the other consumers continue.
8. Measure CPU and gaming FPS impact under sustained high traffic. Native compilation, schema tests, and the Windows session lifecycle smoke test do not establish acceptable hardware overhead.

## API references

- [GetBestInterfaceEx](https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getbestinterfaceex)
- [GetIfEntry2](https://learn.microsoft.com/en-us/windows/win32/api/netioapi/nf-netioapi-getifentry2)
- [ETW session properties and system logger flags](https://learn.microsoft.com/en-us/windows/win32/api/evntrace/ns-evntrace-event_trace_properties)
- [TCP event payload fields](https://learn.microsoft.com/en-us/windows/win32/etw/tcpip-v1-typegroup1)
- [UDP event payload fields](https://learn.microsoft.com/en-us/windows/win32/etw/udpip-typegroup1)
