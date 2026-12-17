# Task Manager for Linux

A native Rust desktop task manager with the layout and workflow of the Windows 11 Task Manager. The interface is independently drawn in egui; normal-mode readings come from the running Linux system. `--demo` uses fully fictional fixtures and disables system actions and persistence.

## Start

```sh
cargo build --release
./target/release/linux-task-manager
```

Use `--low-memory` to start with a smaller window, five-second sampling, no graphs, and no process history. It also limits Mesa software-renderer workers to one unless you set `LP_NUM_THREADS` yourself. The process view defaults to a parent/child tree, sorted by memory within each branch. Use **Tree view / List view** to switch layouts; search keeps matching processes and their ancestors visible even in folded branches. **Apps** and **Processes** are separate tabs: Apps shows desktop applications and their helpers, while Processes shows background processes. Application helpers remain in their parent’s tree. Desktop application identities and icons are discovered from installed XDG desktop entries (PNG and SVG); other processes keep a generic icon. Right-click a column heading (or choose **Columns**) to toggle columns. Drag the right edge of any heading to resize its column; widths are saved across restarts for each table (Apps and Processes share their column layout). Wider tables scroll horizontally. **Reset columns** restores the default process/details widths. Drag headings to reorder them, or use the left/right buttons in **Columns**. The selected order is saved, including when Name is moved. Process and Details column selections are saved separately. Select a process and choose **End task**, or right-click for suspend/resume, command copying, and details. Force quit is available in the confirmation dialog. **Ctrl+F** focuses search and **Delete** opens End task.

## Features

- Separate **Apps** and **Processes** tabs for desktop applications (including their helpers) and background processes. Both support search, sorting, tree/list layouts and configurable columns; **Details** lists all processes.
- English and Polish interfaces; **Settings → Language** defaults to automatic detection from the Linux locale and applies immediately.
- CPU total and per-logical-processor graphs; physical memory, cache, and swap readings.
- Disk activity and throughput, network throughput, and available GPU telemetry. **Settings → Hide virtual network adapters** limits the Performance list to hardware-backed Wi-Fi and Ethernet adapters; this preference is saved and applies immediately. If a hidden adapter was selected, Performance selects an available physical adapter or CPU.
- Session process history, aggregated users, XDG startup entry toggles, system and user systemd services.
- Run new task, process termination, suspend/resume, and reduced scheduling priority.
- Persistent theme, start page, sampling speed, window-on-top, confirmation, language, process layout, and column preferences.
- **Settings → General → Default start page** chooses the tab opened at launch (default: **Apps**); an existing saved choice is preserved. **Footer** is a dropdown with independent checkboxes for process count, Load, CPU, GPU, Memory and Swap. Selections apply immediately and persist across restarts, including hiding all counters. Process count, CPU and Memory remain visible by default. Load shows Linux averages for 1, 5 and 15 minutes; GPU shows the highest reported utilization across devices, or — when unavailable. Swap shows used / total space. The footer scrolls horizontally when counters do not fit a narrow window; the update state remains visible.
- Drag the title bar, double-click to maximize, or drag the lower-right corner to resize.

## Application version

In **Settings → About**, click **Check for updates** beside the version number. This makes one on-demand request to the public GitHub Releases API using `/usr/bin/curl`. If a newer stable version is available, follow the link to its release page. The check never installs software and is disabled in demo mode. Use the separate **Updates** page to manage system packages.

## CPU performance

Open **Performance → CPU**. **Overview** is the default. **Logical processors** shows a scrollable grid. The last choice is saved immediately and restored on the next launch. Demo and screenshot sessions leave preferences untouched. Add `--cpu-view logical` to a CPU demo command to start on the grid.

Hover over a graph to compare utilization, clock and temperature at one point in time. The timeline spans up to 60 samples and uses their actual timestamps. A gap in a sensor trace means no reading. Low-memory mode hides graphs and keeps the current measurements.

The clock in the sidebar and overview is the arithmetic mean of the available logical CPU readings. A physical core with two online threads contributes twice when both readings are present. The readings count shows coverage. **Fastest core** uses the highest current reading. The maximum is the highest frequency reported by the driver for the hardware. Enabling boost allows higher frequencies when conditions permit.

When Linux identifies both core types, blue and purple distinguish P-cores and E-cores. The same group label marks threads on one physical core. Click a tile to see the Linux socket and core identifiers, sibling threads, utilization and current, base and maximum clocks.

**Diagnostics** shows the last interval and the thermal and power-limit indicators available on the machine. Click a warning for the same details. The first sample only establishes counter baselines. Missing counters appear as unavailable. Temperature alone does not trigger a throttling warning.

## Application details

Double-click any application or process row, or right-click and choose **Application details**. The page shows its owner/UID, PID and parent, scheduling priority, thread count, elapsed time (days:hours:minutes:seconds), own RSS and the CPU/RSS/disk totals of its complete current process tree. Shared memory can be counted multiple times. A missing child I/O counter makes the disk total unavailable. Three small graphs retain at most 60 samples taken after opening the page; they are disabled in low-memory mode. Subprocesses include hidden descendants, remain virtualized, can be searched from the title bar, and open their own details on double-click. Right-click a subprocess for its properties or End task.

**End task** is the primary action and uses the existing confirmation and PID-safe signaling. **Parent process** links to the current parent's details when its identity is still valid; missing/exited/reused parents are not navigable. **Properties** shows current process attributes and offers **Reduce priority** (nice +10) and **Suspend / Resume**, including the existing Polkit flow when needed. **Back** or **Alt+Left** restores the originating tab and search. An exited process keeps its last identity/details; current resource totals become zero and process actions are disabled, even if its PID is reused.

**Installation** queries package records only when a detail page opens, on a separate worker with bounded command output/runtime. It supports deb, Flatpak, Snap, rpm and pacman; AppImage is identified when its launch environment and executable mount agree. Installed versions describe the package record, which may differ from a running process after an upgrade. No application executable is launched to obtain a version. Unknown/manual installations, permission failures, deleted executables and missing version fields show unavailable data rather than guessed values. `--application <pid>` opens this page directly; public captures must still use `--demo --language en` (for example `--application 200`).

**Check for updates** runs separately from rendering and reports a candidate only when the package manager provides one. deb/pacman use cached sources; refresh those in your software manager first. Flatpak checks the exact user/system installation and app reference; unsupported custom installations and AppImages explain that their own updater is needed. Snap and dnf query their available updates. **Update** appears after a candidate is known. System updates ask for Polkit authentication; user Flatpaks update as the current user. Arch explicitly offers a full system upgrade, avoiding unsupported partial upgrades. Transactions may install required dependencies and are not interrupted by a timeout. After a successful update, package metadata is reloaded; restart the target application to run the new version. No package tools or authentication run in demo mode.

Click a **Network** cell to authenticate for a short read-only NetHogs measurement. Install `nethogs` using your distribution's software manager first. The GUI remains unprivileged; the helper checks the PID/start time before and after capture and returns only the selected process's combined send/receive rate. A reading marked `*` is the last authorized sample, shown for 10 seconds, rather than a continuously collected counter. Click again to measure. Missing tools, authentication cancellation, capture failures and traffic that cannot be attributed to a process remain unavailable with an explanation. Network namespace/interface totals are never substituted for process traffic.

## Resource design

**Total CPU** (**CPU Razem**) sums the CPU usage of a process and all its descendants, including folded and filtered-out subprocesses. It is enabled by default in Apps and Processes; click its heading to sort, or use Columns to hide or reorder it. Like CPU, it uses a percentage of total system capacity. Both CPU headings show overall system utilization; summing the rows would count descendants more than once. Totals refresh with each sample and remain available in low-memory mode.

Apps and Processes keep resource cells neutral at low usage. Red shading appears above 5% of total CPU capacity (for CPU and Total CPU), 5% of system RAM (for Memory and Total memory), or 1 MiB/s of disk I/O, and grows stronger with higher usage. Missing readings remain neutral.

A single collector thread reads `/proc` and `/sys`; it does not launch `ps`, `top`, or a browser. The UI paints in response to input or a fresh sample. Samples use a replaceable latest-value slot rather than an accumulating queue. Graphs retain at most 60 samples per resource. Rows are virtualized; command lines are bounded. Old session history is pruned above 4096 process identities and is disabled in low memory mode. The release profile uses size optimization, thin LTO, and stripped symbols.

OpenGL driver memory contributes to the process's RAM use, particularly with software rendering. Startup in a completely exhausted system cannot be guaranteed. This version has not been validated in a real out-of-memory condition. Use the release binary for performance measurements. In this isolated Linux environment with software graphics, a short low-memory-mode measurement showed approximately 157 MiB RSS (93 MiB proportional memory, 67 MiB private pages) and 0.6% of one CPU core while idle. This is not an htop-sized memory footprint, and the value will vary by graphics driver and workload.

## Linux integration

The window uses a stable `linux-task-manager` application ID and an embedded icon. Normal startup registers a per-user XDG launcher and its icon under `$XDG_DATA_HOME` (default `~/.local/share`), so Ubuntu shows **Task Manager / Menedżer zadań** in the dock and application menu. Its executable path is refreshed if the binary moves. Screenshot and self-test runs do not register a launcher. On desktops with `DISPLAY`, the app uses X11 (XWayland on Ubuntu Wayland sessions) so **Always on top** works immediately and on subsequent launches. A pure Wayland session without XWayland does not support this window-level request.

Application trees start collapsed; background process trees start fully expanded. Each tab keeps its own manual expansion choices for the session. New applications also start collapsed, and search temporarily reveals matches inside folded branches.

Requires Linux 5.3+ for PID-safe process signals, a graphical X11/Wayland session, and an OpenGL-capable driver (software rendering also works). Process identity is checked and signals use a pidfd, preventing PID reuse from targeting another process. PID 1 and Task Manager itself are protected. The app runs with ordinary user permissions. If a process or system-service operation is denied, an authorization dialog offers **Authenticate…**. Polkit (`pkexec`) then opens the desktop authentication dialog and retries only that operation in a small, root-only helper entry point; the GUI stays unprivileged. The helper accepts an allowlist of process signals, nice +10, and system-service start/stop/restart actions. It rechecks process identity after authentication and never evaluates helper arguments in a shell. A working Polkit desktop agent is required; cancellation leaves the operation unapplied. User service access remains within the current user’s systemd session.

Memory columns report resident memory (RSS). **Memory** is the process's own RSS; **Total memory** (**Pamięć Razem**) adds the RSS of all its descendants in the current sample, even when folded, filtered out by search, or displayed in another tab. A process without descendants shows the same value in both columns. Click the heading to sort branches by their totals; the column can be hidden or reordered like other columns. Existing column preferences gain it next to Memory once on upgrade. Totals across processes or users can count shared pages more than once and are not unique physical RAM usage. Per-process CPU is normalized to total machine capacity. Per-process disk I/O can be hidden by kernel permissions. GPU telemetry follows the interfaces used by the installed Vitals extension: AMD DRM/sysfs counters and NVIDIA `nvidia-smi`. One persistent, read-only NVIDIA query reports utilization, VRAM, temperature, video encode/decode, power and driver version; devices are matched by PCI address. The subprocess is stopped when the collector closes. Unsupported counters show "Not reported"; per-process GPU/network/power columns show — when unavailable, with an explanation on hover. The GPU page uses real readings rather than inferred per-process values. In this isolated test session, `nvidia-smi` cannot communicate with the NVIDIA driver, so actual NVIDIA hardware readings and the desktop authentication round trip still require a normal desktop session.

App history is session-only. Startup toggles create user overrides in the XDG autostart directory and affect future desktop logins. Service controls use `systemctl` and require an available systemd bus and uses Polkit when system-service permissions need elevation. Settings are stored under `$XDG_CONFIG_HOME/linux-task-manager` (or `~/.config/linux-task-manager`).

## Verification

```sh
cargo test
./target/release/linux-task-manager --self-test
./target/release/linux-task-manager --demo --language en --screenshot /tmp/task-manager.png
./target/release/linux-task-manager --demo --language en --page performance --resource cpu --screenshot /tmp/cpu.png
```

The self-test reads live procfs and terminates only its own disposable `sleep` child. Screenshot mode opens without activation, keeps repainting while unfocused, captures after approximately 120 frames, and exits. `--page` accepts `apps`, `processes`, `details`, `services`, `settings`, `users`, `startup-apps`, and `app-history`; `--resource` accepts `cpu`, `memory`, `disk`, `network`, and `gpu` (prefers a device with telemetry, then NVIDIA). `--language auto|en|pl` overrides the language for that run. Automated tests also click tree chevrons, header column menus, the language selector and authorization cancellation without making system changes.

The supplied references are static Windows screenshots, so exact interactive parity cannot be verified. Windows-only metadata is replaced by relevant Linux data. The visual styling uses original vector shapes; no reference artwork is bundled.

## Docker

The **Docker** tab appears after the Docker CLI is detected. It uses the selected Docker context/host and your existing socket permissions. A stopped daemon or denied connection shows an error with stale actions disabled; Task Manager does not change socket permissions or run Docker as root.

- **Projects** groups all running and stopped containers by `com.docker.compose.project`; containers without this label appear under **Standalone containers**. Click any column heading to sort projects by their aggregate value and containers within each project; click again to reverse the order. Resource columns sort numerically, with unavailable values last. Click a chevron to fold a group. Searching reveals folded matches without changing project totals. Container tables inside project and image details support the same heading clicks.
- **Containers** shows sortable CPU, memory, cumulative block/network I/O, writable layer size, image and PIDs. CPU follows Docker's scale (100% is one logical CPU and values can exceed 100%); memory excludes the cache subtracted by Docker CLI. A dash means telemetry is unavailable. I/O counters are totals since start, not transfer rates. Writable/root filesystem sizes exclude volumes and are not complete disk usage.
- **Images** deduplicates image IDs, shows tags, logical image size, running/total container references (including stopped containers), layer count and dependent image count. **Unused** means no container references the image; it may still share layers. Sizes include shared layers and cannot be summed to estimate physical disk usage. A dependent image has the recorded parent ID or a longer matching complete base layer prefix; modern builds do not always retain ancestry.

**Docker tables** use the same two-line headers, numeric alignment, column separators and selection as Processes. Choose **Columns** in the toolbar or right-click a header; drag headings to reorder and edges to resize. Container/project lists and embedded container tables share one saved layout; Images has its own. Reset columns restores widths too. Header totals and the overview include the complete inventory (or the selected detail's members), independent of search and folding, without counting project rows twice. The overview shows total Docker CPU/RAM, writable layer sizes and logical root filesystem sizes for running and stopped containers. Root filesystem and image totals can count shared layers more than once; neither includes volumes or represents physical disk usage. Missing active telemetry makes its corresponding total unavailable.

Double-click a row for its detail page. Containers and projects show CPU/memory/disk-rate graphs (60 samples, disabled in low-memory mode), metadata and recent logs; image details show tags/digests, platform, layers and referencing containers. Double-click a container inside a project/image to inspect it. **Back** or **Alt+Left** returns to the selected Docker view. Histories begin on opening details; I/O rate needs two valid samples. Project resource totals cover active members and become unavailable when any active member lacks telemetry. Logs include the last 40 lines per container for up to eight members, limited to 48,000 characters, refreshed with inventory; unavailable logging drivers or empty logs are reported.

Select a container or project to **Start**, **Stop**, **Restart** or **Force stop** its eligible members. The same actions are in the row's context menu. The Delete key requests deletion of the selected container, project members or image. Stop waits up to ten seconds before Docker sends SIGKILL. The existing confirmation preference applies; Force stop always displays a SIGKILL/data loss confirmation. Operations target the exact full container IDs shown in the confirmation. If Docker recreates a container meanwhile, its replacement is not targeted. **Delete** is also available in the toolbar and row context menu, including image and detail views. Deletion always requires confirmation showing the captured full IDs. Container deletion removes writable data while preserving volumes and images; deleting active containers additionally requires the explicit **Force delete running containers** checkbox and sends SIGKILL. Image deletion uses Docker’s normal protection for container references, dependent images and multiple tags; refusal is reported without forcing the operation. Project deletion removes only the captured containers, never Compose files or volumes. The inventory refreshes after each operation, including errors; vanished selections and details are cleared.

Docker polling runs in the background only on its page, no faster than five seconds (ten in low-memory mode). Pausing updates also pauses automatic Docker polling; **Refresh** performs one read. Inventory is safely bounded at 256 unique items per kind and 64 KiB per command output pipe; an exceeded limit reports an error. All controls and CLI queries are disabled in synthetic demo mode. Public examples:

```sh
./target/release/linux-task-manager --demo --language en --page docker --docker-view projects --screenshot /tmp/docker-projects.png
./target/release/linux-task-manager --demo --language en --page docker --docker-view containers --screenshot /tmp/docker-containers.png
./target/release/linux-task-manager --demo --language en --page docker --docker-view images --screenshot /tmp/docker-images.png
./target/release/linux-task-manager --demo --language en --page docker --docker-project workspace --screenshot /tmp/docker-project.png
```

`--docker-container <full-id>` and `--docker-image <sha256:id>` open details directly when combined with `--page docker`.

## Updates

Open **Updates** in the sidebar or start with `--page updates`. A background check starts once at launch, or on first opening this page in low-memory mode. **Check again** queries the detected tools. Some of these checks contact package repositories. APT and pacman read local indexes, so refresh those in your distribution's software manager for the latest results. Flatpak checks applications and runtimes separately for user and system installations. Custom installations and standalone AppImages need their own updater.

Search by name or package identifier. Use a source filter to narrow the table. The navigation badge counts outstanding packages across sources. The table shows available sizes and marks APT candidates from security suites. A dash indicates missing metadata. A partial download total ends with `+ ?`. Hover over a row to read the full identifier and versions.

**Update all** covers all listed sources, including rows hidden by a filter. Checking rows changes the button to **Update selected**. The selection survives filtering. Choosing any pacman package selects the entire pacman group and runs a full system upgrade, including newly available packages. Managers can resolve additional dependencies. Each click that includes system packages starts one Polkit authorization for the selected system groups. Cancelling authentication stops the queue. An individual manager failure leaves the remaining groups eligible to run. User Flatpaks run last as the current user and never request administrator access through this helper. A retry is a new operation.

Switch pages freely during a transaction. The footer tracks the queue. APT can report separate download and installation percentages. Otherwise progress counts packages in finished transactions. Expand **Update log** to see messages, including any rates provided by the manager. A follow-up check identifies still-pending packages for **Retry**. Check again if verification failed. A restart notice appears when Linux exposes `/run/reboot-required`. Other systems may require a restart without creating this marker.

**Update history** contains the last 20 runs from this page, with the most recent 32 KiB of output per run. Logs may contain package names, repository URLs and diagnostics. They stay in `$XDG_CONFIG_HOME/linux-task-manager/update-history.json` (default `~/.config/linux-task-manager/update-history.json`). Demo mode uses fictional rows and disables checks, installations and history access.
