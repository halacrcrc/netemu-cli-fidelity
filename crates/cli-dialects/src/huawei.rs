//! 华为 VRP 独立命令树（阶段 4A 与 `comware::build()` 拆分）。
//!
//! 本文件只定义 VRP 语法；Comware 专属字面量（`Vlan-interface` /
//! `port access vlan` / `permit` / `Bridge-Aggregation` / `line vty` /
//! `security-zone name` 等）在 `comware.rs`，不得混用。
//! 两棵树共享 `crate::cmd` handler、参数工具、`specs` 规格机制与 `sim-core` 状态；
//! 接口名、提示符、报错与 show 输出按方言在 `ifname` / `show` / `lib` 中处理。

use cli_engine::{CNode, CliError, CmdFn, Ctx, Mode, ParamKind};

use crate::cmd;
use crate::Trees;

fn h_system_view(c: &mut Ctx) -> Result<String, CliError> {
    c.sess.mode = Mode::Config;
    Ok(String::new())
}

fn h_quit(c: &mut Ctx) -> Result<String, CliError> {
    // Stage 2B / H6：区域视图 quit 退回进程视图（保留进程号），
    // 进程视图 quit 才退回系统视图；IOS 的 h_exit 不受影响。
    if c.sess.mode == Mode::OspfArea {
        c.sess.mode = Mode::Ospf;
        if let Some((pid, _)) = c.sess.sub.ospf {
            c.sess.sub.ospf = Some((pid, 0));
        }
        return Ok(String::new());
    }
    // 阶段 6A：安全策略规则视图 quit 只退一级到安全策略视图（V9），
    // 安全策略视图 quit 才退回系统视图；不再把规则视图直接跳回系统视图。
    if c.sess.mode == Mode::SecurityRule {
        c.sess.mode = Mode::SecurityPolicy;
        c.sess.sub.rule = None;
        return Ok(String::new());
    }
    c.sess.mode = match c.sess.mode {
        Mode::If
        | Mode::Pool
        | Mode::Acl
        | Mode::Line
        | Mode::Aaa
        | Mode::Mst
        | Mode::Ospf
        | Mode::Bgp
        | Mode::Isis
        | Mode::RoutePolicy
        | Mode::Zone
        | Mode::SecurityPolicy
        | Mode::Ipsec
        | Mode::Ospfv3
        | Mode::Vlan
        | Mode::ClassMap
        | Mode::PolicyMap
        | Mode::Srv6Policy
        | Mode::PolicyMapClass => Mode::Config,
        _ => Mode::Exec,
    };
    if c.sess.mode != Mode::If {
        c.sess.cur_if = None;
        c.sess.sub = Default::default();
    }
    Ok(String::new())
}

fn h_return(c: &mut Ctx) -> Result<String, CliError> {
    c.sess.mode = Mode::Exec;
    c.sess.cur_if = None;
    c.sess.sub = Default::default();
    Ok(String::new())
}

fn h_undo_shutdown(c: &mut Ctx) -> Result<String, CliError> {
    cmd::shutdown(c, true)
}

fn h_shutdown(c: &mut Ctx) -> Result<String, CliError> {
    cmd::shutdown(c, false)
}

/// `source A.B.C.D wildcard [destination A.B.C.D wildcard]`。
fn acl_rule_source(handler: CmdFn) -> CNode {
    CNode::lit("source", "Specify the source address").kid(
        CNode::param(ParamKind::Ipv4, "src", "Source address").kid(
            CNode::param(ParamKind::Wildcard, "src_wildcard", "Wildcard bits")
                .run(handler)
                .kid(
                    CNode::lit("destination", "Specify the destination address").kid(
                        CNode::param(ParamKind::Ipv4, "dst", "Destination address").kid(
                            CNode::param(ParamKind::Wildcard, "dst_wildcard", "Wildcard bits")
                                .run(handler),
                        ),
                    ),
                ),
        ),
    )
}

/// `permit|deny {source ... | icmp source ...}`。
fn acl_rule_action() -> CNode {
    CNode::param(ParamKind::Word, "action", "deny | permit")
        .kid(acl_rule_source(cmd::acl_rule))
        .kid(CNode::lit("icmp", "ICMP protocol").kid(acl_rule_source(cmd::acl_rule_icmp)))
}

/// undo 子树：`undo shutdown` / `undo ip address` / `undo eth-trunk`
fn undo_branch() -> CNode {
    CNode::lit("undo", "Negate a command or set its defaults")
        .kid(CNode::lit("shutdown", "Undo the shutdown state").run(h_undo_shutdown))
        .kid(
            CNode::lit("ip", "IP information")
                .kid(CNode::lit("address", "Remove the IP address").run(cmd::no_ip_address))
                .kid(
                    CNode::lit("route-static", "Delete a static route")
                        .run(cmd::no_static_route)
                        .kid(
                            CNode::param(ParamKind::Ipv4, "dst", "Destination prefix").kid(
                                CNode::param(ParamKind::PrefixLen, "mask", "Prefix length").kid(
                                    CNode::param(ParamKind::Ipv4, "nexthop", "Next-hop IP address"),
                                ),
                            ),
                        ),
                ),
        )
        .kid(CNode::lit("eth-trunk", "Leave the Eth-Trunk").run(cmd::lag_unbind))
        // Stage 2B / H2：恢复默认 STP 优先级并重新选举根桥。
        .kid(
            CNode::lit("stp", "STP negation")
                .kid(
                    CNode::lit("priority", "Restore the default STP priority")
                        .run(cmd::stp_no_priority),
                )
                .kid(CNode::lit("root", "Undo the root bridge role").run(cmd::stp_no_priority)),
        )
        // Stage 2B / H6：撤销 OSPF 进程 / network，配置与协议状态同步。
        .kid(CNode::lit("ospf", "Remove the OSPF process").kid(
            CNode::param(ParamKind::Number, "process", "OSPF process id").run(cmd::ospf_no_process),
        ))
        .kid(
            CNode::lit("network", "Remove an OSPF network statement").kid(
                CNode::param(ParamKind::Ipv4, "net", "Network address").kid(
                    CNode::param(ParamKind::Wildcard, "wildcard", "Wildcard bits")
                        .run(cmd::ospf_no_network),
                ),
            ),
        )
        // Stage 2C / H4：撤销 BGP 进程，配置/会话/路由同步。
        .kid(CNode::lit("bgp", "Remove the BGP process").kid(
            CNode::param(ParamKind::Number, "asn", "Local AS number").run(cmd::bgp_no_process),
        ))
        // Stage 2C / H5：撤销整条 route-policy 或单个节点。
        .kid(
            CNode::lit("route-policy", "Remove a route policy").kid(
                CNode::param(ParamKind::Word, "name", "Route policy name")
                    .run(cmd::route_policy_no)
                    .kid(
                        CNode::lit("node", "Route policy node").kid(
                            CNode::param(ParamKind::Number, "seq", "Node sequence")
                                .run(cmd::route_policy_no),
                        ),
                    ),
            ),
        )
        // Stage 2C / H5：撤销整条 ACL（复用 C5 语义，解除接口绑定并重算策略）。
        .kid(
            CNode::lit("acl", "Remove an ACL")
                .kid(CNode::param(ParamKind::Number, "number", "ACL number").run(cmd::acl_no_all)),
        )
        .kid(CNode::lit("port", "Port commands").kid(
            CNode::lit("default", "Reset the default VLAN").kid(
                CNode::lit("vlan", "Restore the default VLAN (VLAN 1)").run(cmd::no_access_vlan),
            ),
        ))
}

fn display_branch() -> CNode {
    CNode::lit("display", "Display information")
        .kid(
            CNode::lit("current-configuration", "Current configuration")
                .run(cmd::show_running_config)
                // 官方格式：display current-configuration [ configuration [ configuration-type
                // [ configuration-instance ] ] | interface [ interface-type [ interface-number ] ]
                // | all | inactive ]（官方为两段式 interface <type> [<number>]）。本项目只支持
                // 单词形式 `interface <name>`（如 g0/0/1），尚未经设备验证。
                .kid(
                    CNode::lit("interface", "Interface configuration")
                        .kid(CNode::param(
                            ParamKind::IfName,
                            "if",
                            "e.g. GigabitEthernet0/0/1",
                        ))
                        .run(cmd::show_running_config_if),
                ),
        )
        .kid(
            CNode::lit("ip", "IP information")
                .kid(CNode::lit("interface", "Interface status").kid(
                    CNode::lit("brief", "Brief information of interfaces").run(cmd::show_brief),
                ))
                .kid(
                    CNode::lit("routing-table", "Display the IP routing table")
                        .run(cmd::show_route)
                        .kid(
                            CNode::lit("vpn-instance", "VPN instance routing table").kid(
                                CNode::param(ParamKind::Word, "name", "VPN instance name")
                                    .run(cmd::show_route_vrf),
                            ),
                        ),
                ),
        )
        .kid(
            CNode::lit("ospf", "Display OSPF information")
                .kid(CNode::lit("peer", "OSPF neighbors").run(cmd::show_ospf_neighbor))
                .kid(CNode::lit("lsdb", "OSPF link state database").run(cmd::show_ospf_db)),
        )
        .kid(
            CNode::lit("ospfv3", "Display OSPFv3 information")
                .kid(CNode::lit("peer", "OSPFv3 neighbors").run(cmd::show_ospfv3_neighbor))
                .kid(CNode::lit("lsdb", "OSPFv3 prefixes").run(cmd::show_ospfv3_db)),
        )
        .kid(CNode::lit("srv6", "Display SRv6 information").run(cmd::show_srv6))
        .kid(CNode::lit("vrrp", "Display VRRP information").run(cmd::show_vrrp))
        .kid(
            CNode::lit("ipv6", "Display IPv6 information")
                .kid(CNode::lit("interface", "IPv6 interfaces").kid(
                    CNode::lit("brief", "Brief IPv6 interface status").run(cmd::show_ipv6_brief),
                ))
                .kid(CNode::lit("routing-table", "IPv6 routing table").run(cmd::show_ipv6_route)),
        )
        .kid(
            CNode::lit("dhcp", "DHCP information").kid(
                CNode::lit("snooping", "DHCP snooping").kid(
                    CNode::lit("user-binding", "DHCP snooping binding table")
                        .run(cmd::show_dhcp_snooping),
                ),
            ),
        )
        .kid(CNode::lit("port-security", "Port security").run(cmd::show_port_security))
        .kid(CNode::lit("port-isolate", "Port isolation").run(cmd::show_port_isolate))
        .kid(CNode::lit("mux-vlan", "MUX VLAN").run(cmd::show_mux_vlan))
        .kid(CNode::lit("storm-control", "Storm control").run(cmd::show_qos))
        .kid(CNode::lit("qos", "QoS statistics").run(cmd::show_qos))
        .kid(
            CNode::lit("bgp", "Display BGP information")
                .kid(CNode::lit("peer", "BGP peers").run(cmd::show_bgp_summary))
                .kid(CNode::lit("routing-table", "BGP routing table").run(cmd::show_bgp_table)),
        )
        .kid(
            CNode::lit("isis", "Display IS-IS information")
                .kid(CNode::lit("peer", "IS-IS peers").run(cmd::show_isis_neighbors))
                .kid(CNode::lit("lsdb", "IS-IS link state database").run(cmd::show_isis_db)),
        )
        .kid(
            CNode::lit("mpls", "Display MPLS information")
                .kid(CNode::lit("lsp", "Static LSPs").run(cmd::show_mpls)),
        )
        .kid(
            CNode::lit("route-policy", "Display route policy information")
                .run(cmd::show_route_policy),
        )
        // 阶段 6A：VRP 只承诺 `display security-policy`（含 rule name 明细，V9）；
        // Comware 的 `display security-zone` 属其独立树，不再混入 VRP。
        .kid(
            CNode::lit("security-policy", "Display security policy")
                .run(cmd::show_security_policy)
                .kid(
                    CNode::lit("rule", "Display a security policy rule").kid(
                        CNode::lit("name", "Rule name").kid(
                            CNode::param(ParamKind::Word, "name", "Rule name")
                                .run(cmd::show_security_policy_rule),
                        ),
                    ),
                ),
        )
        .kid(
            CNode::lit("ipsec", "Display IPsec information")
                .kid(CNode::lit("tunnel", "Display static tunnels").run(cmd::show_ipsec)),
        )
        .kid(
            CNode::lit("sslvpn", "Display SSL VPN information")
                .kid(CNode::lit("session", "Display SSL VPN sessions").run(cmd::show_sslvpn)),
        )
        .kid(CNode::lit("wlan", "Display WLAN information").run(cmd::show_wlan))
        .kid(CNode::lit("vxlan", "Display VXLAN information").run(cmd::show_vxlan))
        .kid(CNode::lit("evpn", "Display EVPN information").run(cmd::show_evpn))
        .kid(CNode::lit("stack", "Display stack information").run(cmd::show_stack))
        .kid(CNode::lit("mlag", "Display M-LAG information").run(cmd::show_mlag))
        .kid(
            CNode::lit("firewall", "Display firewall information")
                .kid(CNode::lit("zone", "Display security zones").run(cmd::show_security_zone))
                // 阶段 6A 基线：`display firewall session table`（V3/V9）。
                .kid(
                    CNode::lit("session", "Display session table information").kid(
                        CNode::lit("table", "Display the session table")
                            .run(cmd::show_security_session),
                    ),
                ),
        )
        .kid(CNode::lit("vlan", "Display VLAN information").run(cmd::show_vlan))
        .kid(CNode::lit("mac-address", "Display the MAC address table").run(cmd::show_mac))
        .kid(
            CNode::lit("acl", "Display ACL information")
                .run(cmd::show_acl)
                .kid(CNode::lit("all", "Display all ACLs").run(cmd::show_acl)),
        )
        .kid(
            CNode::lit("nat", "Display NAT information")
                .run(cmd::show_nat)
                .kid(CNode::lit("session", "Display NAT sessions").run(cmd::show_nat)),
        )
        .kid(
            CNode::lit("stp", "Display spanning tree information")
                .run(cmd::show_stp)
                .kid(CNode::lit("brief", "Brief information of spanning tree").run(cmd::show_stp)),
        )
        .kid(
            CNode::lit("eth-trunk", "Display Eth-Trunk information")
                .run(cmd::show_lag)
                .kid(
                    CNode::param(ParamKind::Number, "group", "Eth-Trunk ID, 1-128")
                        .run(cmd::show_lag),
                ),
        )
}

/// 本地用户配置（VRP：`password irreversible-cipher` / `privilege level`）。
/// Comware 的 `class manage` / `password simple` / `user-role` 在 `comware.rs`。
fn local_user_node() -> CNode {
    CNode::lit("local-user", "Configure a local user").kid(
        CNode::param(ParamKind::Word, "name", "User name")
            .kid(
                CNode::lit("password", "Set the user password")
                    .kid(
                        CNode::lit("cipher", "Cipher text").kid(
                            CNode::param(ParamKind::Word, "secret", "Password")
                                .run(cmd::mgmt_user_password),
                        ),
                    )
                    .kid(
                        CNode::lit("irreversible-cipher", "Irreversible cipher").kid(
                            CNode::param(ParamKind::Word, "secret", "Password")
                                .run(cmd::mgmt_user_password),
                        ),
                    ),
            )
            .kid(
                CNode::lit("privilege", "Set the privilege level").kid(
                    CNode::lit("level", "Privilege level").kid(
                        CNode::param(ParamKind::Number, "privilege", "0-15 level")
                            .run(cmd::mgmt_user_privilege),
                    ),
                ),
            )
            .kid(
                CNode::lit("service-type", "Allowed service types").kid(
                    CNode::param(ParamKind::WordList, "services", "telnet | ssh | all")
                        .run(cmd::mgmt_user_service),
                ),
            ),
    )
}

fn mpls_lsp_node() -> CNode {
    CNode::lit("static-lsp", "Static label switched path")
        .kid(
            CNode::lit("ingress", "Ingress LSR").kid(
                CNode::param(ParamKind::Word, "name", "LSP name").kid(
                    CNode::lit("destination", "FEC destination").kid(
                        CNode::param(ParamKind::Ipv4, "net", "Destination network").kid(
                            CNode::param(ParamKind::PrefixLen, "len", "Prefix length").kid(
                                CNode::lit("nexthop", "Next hop").kid(
                                    CNode::param(ParamKind::Ipv4, "nexthop", "Next hop IP").kid(
                                        CNode::lit("out-label", "Out label").kid(
                                            CNode::param(ParamKind::Number, "out", "Out label")
                                                .run(cmd::mpls_lsp_ingress)
                                                .kid(
                                                    CNode::lit("vrf", "VPN instance").kid(
                                                        CNode::param(
                                                            ParamKind::Word,
                                                            "vrf",
                                                            "VRF name",
                                                        )
                                                        .run(cmd::mpls_lsp_ingress)
                                                        .kid(
                                                            CNode::lit("vpn-label", "VPN label")
                                                                .kid(
                                                                    CNode::param(
                                                                        ParamKind::Number,
                                                                        "vpn",
                                                                        "VPN label",
                                                                    )
                                                                    .run(cmd::mpls_lsp_ingress),
                                                                ),
                                                        ),
                                                    ),
                                                )
                                                .kid(
                                                    CNode::lit("vpn-label", "VPN label").kid(
                                                        CNode::param(
                                                            ParamKind::Number,
                                                            "vpn",
                                                            "VPN label",
                                                        )
                                                        .run(cmd::mpls_lsp_ingress),
                                                    ),
                                                ),
                                        ),
                                    ),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        )
        .kid(
            CNode::lit("transit", "Transit LSR").kid(
                CNode::param(ParamKind::Word, "name", "LSP name").kid(
                    CNode::lit("incoming-label", "Incoming label").kid(
                        CNode::param(ParamKind::Number, "in", "In label").kid(
                            CNode::lit("nexthop", "Next hop").kid(
                                CNode::param(ParamKind::Ipv4, "nexthop", "Next hop IP").kid(
                                    CNode::lit("out-label", "Out label").kid(
                                        CNode::param(ParamKind::Number, "out", "Out label")
                                            .run(cmd::mpls_lsp_transit),
                                    ),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
        )
        .kid(
            CNode::lit("egress", "Egress LSR").kid(
                CNode::param(ParamKind::Word, "name", "LSP name").kid(
                    CNode::lit("incoming-label", "Incoming label").kid(
                        CNode::param(ParamKind::Number, "in", "In label")
                            .run(cmd::mpls_lsp_egress)
                            .kid(
                                CNode::lit("vrf", "VPN instance").kid(
                                    CNode::param(ParamKind::Word, "vrf", "VRF name")
                                        .run(cmd::mpls_lsp_egress),
                                ),
                            ),
                    ),
                ),
            ),
        )
}

pub fn build() -> Trees {
    let ping = || {
        CNode::lit("ping", "Check the network connectivity")
            .kid(CNode::param(
                ParamKind::Ipv4,
                "target",
                "IP address of target",
            ))
            .kid(
                CNode::lit("ipv6", "IPv6 connectivity").kid(
                    CNode::param(ParamKind::Word, "target", "IPv6 address of target")
                        .run(cmd::ping_ipv6),
                ),
            )
            .run(cmd::ping)
    };
    let login_cmds = || {
        vec![
            CNode::lit("telnet", "Open a Telnet connection")
                .kid(CNode::param(
                    ParamKind::Ipv4,
                    "target",
                    "IP address of target",
                ))
                .run(cmd::telnet_login),
            CNode::lit("ssh", "Open an SSH connection")
                .kid(CNode::param(
                    ParamKind::Ipv4,
                    "target",
                    "IP address of target",
                ))
                .run(cmd::ssh_login),
        ]
    };

    Trees {
        exec: vec![
            CNode::lit("system-view", "Enter the system view").run(h_system_view),
            ping(),
            display_branch(),
            CNode::lit("save", "Save the current configuration").run(cmd::save_msg),
            // 阶段 6A 基线：清除会话表（V3）。用户视图可执行。
            CNode::lit("reset", "Reset operation").kid(CNode::lit("firewall", "Firewall").kid(
                CNode::lit("session", "Session").kid(
                    CNode::lit("table", "Clear the session table").run(cmd::reset_security_session),
                ),
            )),
            CNode::lit("quit", "Quit to the user view").run(h_quit),
        ]
        .into_iter()
        .chain(login_cmds())
        .collect(),
        priv_: vec![], // VRP/Comware 无特权模式
        config: vec![
            CNode::lit("sysname", "Set the system name")
                .kid(CNode::param(ParamKind::Word, "name", "System name"))
                .run(cmd::hostname),
            CNode::lit("ospf", "OSPF process")
                .kid(CNode::param(ParamKind::Number, "pid", "Process ID").run(cmd::ospf_enter)),
            CNode::lit("ospfv3", "OSPFv3 process")
                .kid(CNode::param(ParamKind::Number, "pid", "Process ID").run(cmd::ospfv3_enter)),
            CNode::lit("srv6", "SRv6 configuration")
                .kid(
                    CNode::lit("locator", "Locator prefix").kid(
                        CNode::param(ParamKind::Word, "prefix", "e.g. 2001:db8:100::/64")
                            .run(cmd::srv6_locator),
                    ),
                )
                .kid(
                    CNode::lit("sid", "Local SID")
                        .kid(CNode::param(ParamKind::Word, "sid", "IPv6 SID").run(cmd::srv6_sid)),
                )
                .kid(
                    CNode::lit("route", "Static SRv6 route").kid(
                        CNode::param(ParamKind::Word, "prefix", "Destination /64")
                            .kid(
                                CNode::lit("sid", "Remote SID").kid(
                                    CNode::param(ParamKind::Word, "sid", "IPv6 SID")
                                        .run(cmd::srv6_route),
                                ),
                            )
                            .kid(
                                CNode::lit("policy", "Reference an SRv6 Policy").kid(
                                    CNode::param(ParamKind::Word, "policy", "Policy name")
                                        .run(cmd::srv6_route_policy),
                                ),
                            ),
                    ),
                )
                .kid(
                    CNode::lit("policy", "SRv6 Policy").kid(
                        CNode::param(ParamKind::Word, "name", "Policy name").kid(
                            CNode::lit("color", "Color").kid(
                                CNode::param(ParamKind::Number, "color", "Color value").kid(
                                    CNode::lit("end-point", "Policy end point").kid(
                                        CNode::param(ParamKind::Word, "endpoint", "IPv6 end point")
                                            .run(cmd::srv6_policy_enter),
                                    ),
                                ),
                            ),
                        ),
                    ),
                ),
            CNode::lit("bgp", "BGP process")
                .kid(CNode::param(ParamKind::Number, "asn", "Local AS number").run(cmd::bgp_enter)),
            CNode::lit("security-policy", "Security policy")
                .run(cmd::security_policy_enter)
                .kid(CNode::lit("ip", "IP security policy").run(cmd::security_policy_enter)),
            CNode::lit("firewall", "Firewall configuration").kid(
                CNode::lit("zone", "Security zone").kid(
                    CNode::param(ParamKind::Word, "zone", "Zone name")
                        .run(cmd::security_zone_enter),
                ),
            ),
            // Comware 的 security-zone name 不进入 VRP 树（阶段 4A 双向隔离）。
            CNode::lit("ipsec", "IPsec configuration").kid(
                CNode::lit("tunnel", "Static site-to-site tunnel").kid(
                    CNode::param(ParamKind::Word, "name", "Tunnel name").kid(
                        CNode::lit("local", "Local endpoint").kid(
                            CNode::param(ParamKind::Ipv4, "local", "Local IP").kid(
                                CNode::lit("remote", "Remote endpoint").kid(
                                    CNode::param(ParamKind::Ipv4, "remote", "Remote IP")
                                        .run(cmd::ipsec_enter),
                                ),
                            ),
                        ),
                    ),
                ),
            ),
            CNode::lit("sslvpn", "SSL VPN gateway").kid(
                CNode::lit("virtual-ip", "Virtual IP pool").kid(
                    CNode::param(ParamKind::Ipv4, "net", "Pool network").kid(
                        CNode::param(ParamKind::PrefixLen, "len", "Prefix length")
                            .run(cmd::sslvpn_pool),
                    ),
                ),
            ),
            CNode::lit("wlan", "WLAN configuration")
                .kid(
                    CNode::lit("ssid", "Set the SSID").kid(
                        CNode::param(ParamKind::Word, "ssid", "SSID name").run(cmd::wlan_ssid),
                    ),
                )
                .kid(
                    CNode::lit("security", "WLAN security")
                        .kid(CNode::lit("open", "Open network").run(cmd::wlan_security_open))
                        .kid(
                            CNode::lit("wpa2", "WPA2").kid(
                                CNode::lit("psk", "Pre-shared key").kid(
                                    CNode::param(ParamKind::Word, "psk", "Passphrase")
                                        .run(cmd::wlan_security_wpa2),
                                ),
                            ),
                        )
                        .kid(
                            CNode::lit("wpa3", "WPA3-SAE").kid(
                                CNode::lit("sae", "SAE passphrase").kid(
                                    CNode::param(ParamKind::Word, "psk", "Passphrase")
                                        .run(cmd::wlan_security_wpa3),
                                ),
                            ),
                        ),
                )
                .kid(
                    CNode::lit("vlan", "Service VLAN").kid(
                        CNode::param(ParamKind::Number, "vlan", "VLAN ID").run(cmd::wlan_vlan),
                    ),
                )
                .kid(CNode::lit("priority", "AP selection priority").kid(
                    CNode::param(ParamKind::Number, "priority", "0-255").run(cmd::wlan_priority),
                )),
            CNode::lit("vxlan", "VXLAN configuration")
                .kid(
                    CNode::lit("local", "Local VTEP")
                        .kid(CNode::param(ParamKind::Ipv4, "ip", "VTEP IP").run(cmd::vxlan_local)),
                )
                .kid(
                    CNode::lit("peer", "Remote VTEP")
                        .kid(CNode::param(ParamKind::Ipv4, "ip", "Peer IP").run(cmd::vxlan_peer)),
                )
                .kid(CNode::lit("vni", "VNI mapping").kid(
                    CNode::param(ParamKind::Number, "vni", "VNI").kid(
                        CNode::lit("vlan", "Service VLAN").kid(
                            CNode::param(ParamKind::Number, "vlan", "VLAN ID").run(cmd::vxlan_vni),
                        ),
                    ),
                )),
            CNode::lit("evpn", "EVPN control plane")
                .kid(CNode::lit("enable", "Enable EVPN").run(cmd::evpn_enable))
                .kid(
                    CNode::lit("peer", "EVPN peer")
                        .kid(CNode::param(ParamKind::Ipv4, "ip", "Peer VTEP").run(cmd::evpn_peer)),
                ),
            // 阶段 5A：抽象 `ltm` 命令已移除；LTM 只属于独立 Dialect::Tmos / tmsh。
            CNode::lit("stack", "Stack/IRF configuration")
                .kid(CNode::lit("domain", "Stack domain").kid(
                    CNode::param(ParamKind::Number, "domain", "Domain ID").run(cmd::stack_domain),
                ))
                .kid(CNode::lit("member", "Member ID").kid(
                    CNode::param(ParamKind::Number, "member", "Member ID").run(cmd::stack_member),
                ))
                .kid(
                    CNode::lit("priority", "Master priority").kid(
                        CNode::param(ParamKind::Number, "priority", "Priority")
                            .run(cmd::stack_priority),
                    ),
                ),
            CNode::lit("mlag", "M-LAG configuration").kid(
                CNode::lit("domain", "M-LAG domain").kid(
                    CNode::param(ParamKind::Number, "domain", "Domain ID").run(cmd::mlag_domain),
                ),
            ),
            CNode::lit("capwap", "CAPWAP configuration").kid(
                CNode::lit("ac", "Controller address")
                    .kid(CNode::param(ParamKind::Ipv4, "ip", "AC IP").run(cmd::capwap_ac)),
            ),
            CNode::lit("route-policy", "Create a route policy").kid(
                CNode::param(ParamKind::Word, "name", "Route policy name").kid(
                    CNode::param(ParamKind::Word, "action", "permit | deny").kid(
                        CNode::lit("node", "Route policy node").kid(
                            CNode::param(ParamKind::Number, "seq", "Node sequence")
                                .run(cmd::route_policy_enter),
                        ),
                    ),
                ),
            ),
            CNode::lit("isis", "IS-IS process")
                .kid(CNode::param(ParamKind::Number, "pid", "Process ID").run(cmd::isis_enter)),
            mpls_lsp_node(),
            CNode::lit("aaa", "Authentication, authorization and accounting")
                .run(cmd::mgmt_enter_aaa),
            local_user_node(),
            CNode::lit("user-interface", "Configure terminal user interfaces").kid(
                CNode::lit("vty", "Virtual terminal lines").kid(
                    CNode::param(ParamKind::Number, "first", "First line number").kid(
                        CNode::param(ParamKind::Number, "last", "Last line number")
                            .run(cmd::mgmt_enter_line),
                    ),
                ),
            ),
            // Comware 的 line vty 不进入 VRP 树（阶段 4A 双向隔离）。
            CNode::lit("vlan", "VLAN commands")
                .run(cmd::create_vlans)
                .kid(CNode::param(ParamKind::Number, "vlan", "VLAN ID, 1-4094"))
                .kid(
                    CNode::lit("batch", "Create VLANs in batch")
                        .run(cmd::create_vlans_list)
                        .kid(CNode::param(
                            ParamKind::VlanList,
                            "vlans",
                            "VLAN list, e.g. 10 20-24",
                        )),
                ),
            CNode::lit("ip", "IP configuration subcommands")
                .kid(CNode::lit("vpn-instance", "Create a VPN instance").kid(
                    CNode::param(ParamKind::Word, "name", "VPN instance name").run(cmd::vrf_create),
                ))
                .kid(
                    CNode::lit("route-static", "Establish static routes")
                        .run(cmd::static_route)
                        .kid(
                            CNode::param(ParamKind::Ipv4, "dst", "Destination prefix").kid(
                                CNode::param(ParamKind::PrefixLen, "mask", "Prefix length").kid(
                                    CNode::param(ParamKind::Ipv4, "nexthop", "Next-hop IP address"),
                                ),
                            ),
                        )
                        .kid(
                            CNode::lit("vpn-instance", "VRF static route").kid(
                                CNode::param(ParamKind::Word, "name", "VPN instance").kid(
                                    CNode::param(ParamKind::Ipv4, "dst", "Destination").kid(
                                        CNode::param(ParamKind::PrefixLen, "mask", "Prefix length")
                                            .kid(
                                                CNode::param(
                                                    ParamKind::Ipv4,
                                                    "nexthop",
                                                    "Next hop",
                                                )
                                                .run(cmd::vrf_static),
                                            ),
                                    ),
                                ),
                            ),
                        ),
                )
                .kid(
                    CNode::lit("pool", "Create a DHCP address pool")
                        .kid(CNode::param(ParamKind::Word, "name", "Name of the pool"))
                        .run(cmd::dhcp_pool_enter),
                ),
            CNode::lit("ipv6", "IPv6 configuration").kid(
                CNode::lit("route-static", "IPv6 static route").kid(
                    CNode::param(ParamKind::Word, "prefix", "Prefix, e.g. 2001:db8:2::/64")
                        .kid(
                            CNode::param(ParamKind::Number, "len", "Prefix length").kid(
                                CNode::param(ParamKind::Word, "nexthop", "Next hop IPv6 address")
                                    .run(cmd::ipv6_route),
                            ),
                        )
                        .kid(
                            CNode::param(ParamKind::Word, "nexthop", "Next hop IPv6 address")
                                .run(cmd::ipv6_route),
                        ),
                ),
            ),
            CNode::lit("acl", "Create an ACL and enter ACL view")
                .kid(
                    CNode::param(
                        ParamKind::Number,
                        "number",
                        "2000-2999 basic, 3000-3999 advanced",
                    )
                    .run(cmd::acl_enter),
                )
                .kid(
                    CNode::param(ParamKind::Word, "kind", "basic | advanced").kid(
                        CNode::param(
                            ParamKind::Number,
                            "number",
                            "2000-2999 basic, 3000-3999 advanced",
                        )
                        .run(cmd::acl_enter),
                    ),
                ),
            CNode::lit("nat", "NAT configuration").kid(
                CNode::lit("static", "Static NAT").run(cmd::nat_static).kid(
                    CNode::lit("global", "Specify the global (public) IP").kid(
                        CNode::param(ParamKind::Ipv4, "outside", "Inside global IP").kid(
                            CNode::lit("inside", "Specify the inside (private) IP").kid(
                                CNode::param(ParamKind::Ipv4, "inside", "Inside local IP")
                                    .run(cmd::nat_static),
                            ),
                        ),
                    ),
                ),
            ),
            CNode::lit("dhcp", "DHCP configuration").kid(
                CNode::lit("snooping", "DHCP snooping").kid(
                    CNode::lit("enable", "Enable DHCP snooping").run(cmd::dhcp_snooping_enable),
                ),
            ),
            CNode::lit("stp", "Spanning Tree Protocol subgroup")
                .run(|c| cmd::stp_enable(c, true))
                .kid(
                    CNode::lit("mode", "Spanning tree mode")
                        .kid(CNode::lit("rstp", "Rapid Spanning Tree").run(cmd::stp_mode_rstp))
                        .kid(CNode::lit("stp", "802.1D Spanning Tree").run(cmd::stp_mode_stp))
                        .kid(CNode::lit("mstp", "Multiple Spanning Tree").run(cmd::stp_mode_mst)),
                )
                .kid(
                    CNode::lit("instance", "MST instance").kid(
                        CNode::param(ParamKind::Number, "id", "MST instance, 1-4094").kid(
                            CNode::lit("priority", "Set the instance bridge priority").kid(
                                CNode::param(ParamKind::Number, "priority", "0-61440, step 4096")
                                    .run(cmd::stp_mst_priority),
                            ),
                        ),
                    ),
                )
                .kid(
                    CNode::lit("region-configuration", "Enter MST region configuration")
                        .run(cmd::stp_enter_mst),
                )
                .kid(
                    CNode::lit("priority", "Set the bridge priority").kid(
                        CNode::param(ParamKind::Number, "priority", "0-61440, step 4096")
                            .run(cmd::stp_priority),
                    ),
                )
                .kid(
                    CNode::lit("root", "Configure this switch as a root bridge").kid(
                        CNode::param(ParamKind::Word, "which", "primary | secondary")
                            .run(cmd::stp_root),
                    ),
                )
                .kid(
                    CNode::lit("disable", "Disable the spanning tree protocol")
                        .run(|c| cmd::stp_enable(c, false)),
                ),
            CNode::lit("interface", "Enter the interface view")
                .run(cmd::interface)
                .kid(CNode::param(
                    ParamKind::IfName,
                    "if",
                    "e.g. GigabitEthernet0/0/0, Vlanif10",
                ))
                .kid(
                    CNode::lit("vlanif", "VLAN interface (SVI)").kid(
                        CNode::param(ParamKind::Number, "vlan", "VLAN ID, 1-4094")
                            .run(cmd::interface_svi),
                    ),
                )
                .kid(
                    CNode::lit("eth-trunk", "Eth-Trunk interface").kid(
                        CNode::param(ParamKind::Number, "lag", "Eth-Trunk ID, 1-128")
                            .run(cmd::interface_lag),
                    ),
                ),
            undo_branch(),
            display_branch(),
            ping(),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
            CNode::lit("save", "Save the current configuration").run(cmd::save_msg),
        ],
        if_: vec![
            CNode::lit("ip", "IP configuration subcommands")
                .kid(
                    CNode::lit("address", "Set the IP address of the interface")
                        .run(cmd::ip_address)
                        .kid(
                            CNode::param(ParamKind::Ipv4, "ip", "IP address").kid(CNode::param(
                                ParamKind::PrefixLen,
                                "mask",
                                "Prefix length",
                            )),
                        ),
                )
                .kid(
                    CNode::lit("binding", "Bind this interface to a VPN instance").kid(
                        CNode::lit("vpn-instance", "VPN instance").kid(
                            CNode::param(ParamKind::Word, "name", "VPN instance name")
                                .run(cmd::vrf_bind),
                        ),
                    ),
                ),
            CNode::lit("mlag", "M-LAG interface").kid(
                CNode::lit("peer-link", "Use this port as the M-LAG peer-link")
                    .run(cmd::mlag_peer_link),
            ),
            CNode::lit("port", "Port commands")
                .kid(
                    CNode::lit("link-type", "Set the port link type")
                        .kid(
                            CNode::lit("access", "Access port (untagged, one VLAN)")
                                .run(cmd::lt_access),
                        )
                        .kid(
                            CNode::lit("trunk", "Trunk port (tagged, multiple VLANs)")
                                .run(cmd::enter_trunk),
                        ),
                )
                .kid(
                    CNode::lit("default", "Set the default (pvid) VLAN of the access port").kid(
                        CNode::lit("vlan", "Set the default VLAN").kid(
                            CNode::param(ParamKind::Number, "vlan", "VLAN ID, 1-4094")
                                .run(cmd::access_vlan),
                        ),
                    ),
                )
                .kid(
                    CNode::lit("trunk", "Trunk port characteristics").kid(
                        CNode::lit("allow-pass", "Allow specified VLANs on the trunk").kid(
                            CNode::lit("vlan", "VLAN list to allow").kid(
                                CNode::param(ParamKind::VlanList, "vlans", "VLAN list, e.g. 10 20")
                                    .run(cmd::trunk_allow),
                            ),
                        ),
                    ),
                ),
            CNode::lit("eth-trunk", "Join an Eth-Trunk").kid(
                CNode::param(ParamKind::Number, "group", "Eth-Trunk ID, 1-128")
                    .run(cmd::lag_bind_dynamic),
            ),
            CNode::lit("mode", "Working mode of the aggregation interface")
                .kid(
                    CNode::lit("lacp-static", "LACP static aggregation mode (VRP)")
                        .run(cmd::lag_mode_lacp),
                )
                .kid(
                    CNode::lit("manual", "Manual load balancing mode (VRP)").kid(
                        CNode::lit("load-balance", "Manual load balancing")
                            .run(cmd::lag_mode_static),
                    ),
                ),
            // Comware 的 link-aggregation mode 不进入 VRP 树。
            CNode::lit("ipv6", "IPv6 interface configuration").kid(
                CNode::lit("address", "Set the IPv6 address").kid(
                    CNode::param(
                        ParamKind::Word,
                        "addr",
                        "Address/prefix, e.g. 2001:db8::1/64",
                    )
                    .run(cmd::ipv6_address),
                ),
            ),
            CNode::lit("ospfv3", "OSPFv3 on this interface").kid(
                CNode::param(ParamKind::Number, "pid", "Process ID").kid(
                    CNode::lit("area", "OSPFv3 area").kid(
                        CNode::param(ParamKind::Number, "area", "Area ID").run(cmd::ospfv3_area),
                    ),
                ),
            ),
            CNode::lit("isis", "IS-IS on this interface")
                .run(cmd::isis_enable_if)
                .kid(
                    CNode::lit("enable", "Enable IS-IS on this interface").run(cmd::isis_enable_if),
                ),
            CNode::lit("stp", "Spanning Tree Protocol subgroup").kid(
                CNode::lit("cost", "Set the port path cost").kid(
                    CNode::param(ParamKind::Number, "cost", "Path cost, 1-200000000")
                        .run(cmd::stp_cost),
                ),
            ),
            CNode::lit("vrrp", "VRRP virtual router").kid(
                CNode::lit("vrid", "VRRP group").kid(
                    CNode::param(ParamKind::Number, "vrid", "VRRP group, 1-255")
                        .kid(CNode::lit("virtual-ip", "Virtual IP address").kid(
                            CNode::param(ParamKind::Ipv4, "vip", "Virtual IP").run(cmd::vrrp_vip),
                        ))
                        .kid(
                            CNode::lit("priority", "Set the priority").kid(
                                CNode::param(ParamKind::Number, "priority", "1-254")
                                    .run(cmd::vrrp_priority),
                            ),
                        )
                        .kid(
                            CNode::lit("preempt-mode", "Enable preemption").run(cmd::vrrp_preempt),
                        ),
                ),
            ),
            CNode::lit("dhcp", "DHCP configuration")
                .kid(
                    CNode::lit("select", "Enable the DHCP server on this interface").kid(
                        CNode::lit("global", "Use global address pools").run(cmd::dhcp_select),
                    ),
                )
                .kid(
                    CNode::lit("snooping", "DHCP snooping")
                        .kid(
                            CNode::lit("trusted", "Trust this port for DHCP servers")
                                .run(cmd::dhcp_snooping_trust),
                        )
                        .kid(
                            CNode::lit("trust", "Trust this port for DHCP servers")
                                .run(cmd::dhcp_snooping_trust),
                        ),
                ),
            CNode::lit("port-security", "Port security")
                .run(cmd::port_security_enable)
                .kid(CNode::lit("enable", "Enable port security").run(cmd::port_security_enable))
                .kid(CNode::lit("max-mac-num", "Max secure MAC addresses").kid(
                    CNode::param(ParamKind::Number, "max", "1-1024").run(cmd::port_security_max),
                ))
                .kid(
                    CNode::lit("protect-action", "Violation action").kid(
                        CNode::param(ParamKind::Word, "action", "shutdown | restrict")
                            .run(cmd::port_security_violation),
                    ),
                ),
            CNode::lit("port-isolate", "Port isolation").kid(
                CNode::lit("enable", "Enable port isolation").kid(
                    CNode::lit("group", "Isolation group").kid(
                        CNode::param(ParamKind::Number, "group", "Group ID")
                            .run(cmd::port_isolate_enable),
                    ),
                ),
            ),
            CNode::lit("mux-vlan", "MUX VLAN port role")
                .kid(CNode::lit("principal", "Principal port").run(cmd::mux_vlan_principal))
                .kid(CNode::lit("separate", "Separate port").run(cmd::mux_vlan_separate))
                .kid(CNode::lit("group", "Group port").kid(
                    CNode::param(ParamKind::Number, "group", "Group ID").run(cmd::mux_vlan_group),
                )),
            CNode::lit("broadcast-suppression", "Broadcast storm suppression").kid(
                CNode::param(ParamKind::Number, "pps", "Broadcast frames per second")
                    .run(cmd::storm_control),
            ),
            CNode::lit("qos", "QoS")
                .kid(
                    CNode::lit("car", "Committed access rate").kid(
                        CNode::lit("inbound", "Inbound direction").kid(
                            CNode::lit("cir", "Committed information rate").kid(
                                CNode::param(ParamKind::Number, "kbps", "Rate in kbps")
                                    .run(cmd::rate_limit),
                            ),
                        ),
                    ),
                )
                .kid(
                    CNode::lit("lr", "Line rate").kid(
                        CNode::lit("inbound", "Inbound direction").kid(
                            CNode::lit("cir", "Committed information rate").kid(
                                CNode::param(ParamKind::Number, "kbps", "Rate in kbps")
                                    .run(cmd::rate_limit),
                            ),
                        ),
                    ),
                ),
            CNode::lit("nat", "NAT configuration").kid(
                CNode::lit("outbound", "Enable Easy-IP NAT for outbound traffic")
                    .run(cmd::nat_outbound),
            ),
            CNode::lit("traffic-filter", "Apply an ACL to this interface").kid(
                CNode::param(ParamKind::Word, "dir", "inbound | outbound").kid(
                    CNode::lit("acl", "Specify an ACL").kid(
                        CNode::param(ParamKind::Number, "acl", "ACL number").run(cmd::acl_apply),
                    ),
                ),
            ),
            undo_branch(),
            CNode::lit("shutdown", "Shut down the interface").run(h_shutdown),
            display_branch(),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        pool: vec![
            CNode::lit("network", "Configure the subnet of the pool")
                .run(cmd::pool_network)
                .kid(
                    CNode::param(ParamKind::Ipv4, "net", "Network address").kid(
                        CNode::lit("mask", "Specify the subnet mask").kid(
                            CNode::param(ParamKind::DottedMask, "mask", "Subnet mask")
                                .run(cmd::pool_network),
                        ),
                    ),
                ),
            CNode::lit("gateway-list", "Configure the gateway address")
                .kid(CNode::param(ParamKind::Ipv4, "gw", "Gateway address").run(cmd::pool_gateway)),
            CNode::lit("dns-list", "Configure the DNS server")
                .kid(CNode::param(ParamKind::Ipv4, "dns", "DNS server address").run(cmd::pool_dns)),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
        ],
        acl: vec![
            CNode::lit("rule", "Add a rule to the ACL").kid(acl_rule_action()),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
        ],
        line: vec![
            CNode::lit("authentication-mode", "Set the authentication mode").kid(
                CNode::param(ParamKind::Word, "mode", "aaa | scheme | password | none")
                    .run(cmd::mgmt_auth_mode),
            ),
            CNode::lit("protocol", "Protocols allowed on this line").kid(
                CNode::lit("inbound", "Inbound protocols").kid(
                    CNode::param(ParamKind::WordList, "protos", "ssh | telnet | all | none")
                        .run(cmd::mgmt_transport),
                ),
            ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        aaa: vec![
            local_user_node(),
            CNode::lit("password", "Set the password of the current user")
                .kid(
                    CNode::lit("simple", "Plain text").kid(
                        CNode::param(ParamKind::Word, "secret", "Password")
                            .run(cmd::mgmt_user_password),
                    ),
                )
                .kid(
                    CNode::lit("cipher", "Cipher text").kid(
                        CNode::param(ParamKind::Word, "secret", "Password")
                            .run(cmd::mgmt_user_password),
                    ),
                ),
            CNode::lit("service-type", "Allowed service types").kid(
                CNode::param(ParamKind::WordList, "services", "telnet | ssh | all")
                    .run(cmd::mgmt_user_service),
            ),
            CNode::lit("authorization-attribute", "Authorization attributes").kid(
                CNode::lit("user-role", "User role").kid(
                    CNode::param(ParamKind::Word, "role", "network-admin | network-operator")
                        .run(cmd::mgmt_user_role),
                ),
            ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        mst: vec![
            CNode::lit("instance", "Map VLANs to an MST instance").kid(
                CNode::param(ParamKind::Number, "id", "MST instance, 1-4094").kid(
                    CNode::lit("vlan", "VLAN list").kid(
                        CNode::param(ParamKind::VlanList, "vlans", "VLAN list, e.g. 10 20-24")
                            .run(cmd::stp_mst_instance_vlan),
                    ),
                ),
            ),
            CNode::lit("region-name", "Region name")
                .kid(CNode::param(ParamKind::Word, "name", "Region name").run(cmd::stp_mst_noop)),
            CNode::lit("revision-level", "Region revision level").kid(
                CNode::param(ParamKind::Number, "rev", "Revision, 0-65535").run(cmd::stp_mst_noop),
            ),
            CNode::lit("active", "Activate the region configuration").kid(
                CNode::lit("region-configuration", "Activate region configuration")
                    .run(cmd::stp_mst_noop),
            ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        ospf: vec![
            CNode::lit("area", "Enter OSPF area view").kid(
                CNode::param(ParamKind::Word, "area", "Area ID, e.g. 0 or 0.0.0.0")
                    .run(cmd::ospf_area_enter),
            ),
            CNode::lit("undo", "Negate an OSPF setting")
                .kid(
                    CNode::lit("area", "Remove an OSPF area").kid(
                        CNode::param(ParamKind::Word, "area", "Area ID").run(cmd::ospf_no_area),
                    ),
                )
                .kid(
                    CNode::lit("network", "Remove an OSPF network statement").kid(
                        CNode::param(ParamKind::Ipv4, "net", "Network address").kid(
                            CNode::param(ParamKind::Wildcard, "wildcard", "Wildcard bits")
                                .run(cmd::ospf_no_network),
                        ),
                    ),
                ),
            display_branch(),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        ospfv3: vec![
            CNode::lit("router-id", "Set the OSPFv3 router ID")
                .kid(CNode::param(ParamKind::Ipv4, "id", "Router ID").run(cmd::ospfv3_router_id)),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        // VRP 的 `vlan <id>` 在阶段 4A 仍是迁移期共享语法，不切换视图；
        // 这里只提供 VLAN 视图的最小退出集合，避免会话滞留，不承诺 VRP 保真。
        vlan: vec![
            display_branch(),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        // 阶段 5A：tmsh 模块只属于独立 Tmos 树，VRP 树不承载任何 tmsh 节点。
        tmos_ltm: vec![],
        tmos_sys: vec![],
        // 阶段 6B：ZBF 子模式只存在于 IOS XE 树。
        class_map: vec![],
        policy_map: vec![],
        policy_map_class: vec![],
        ospf_area: vec![
            CNode::lit("network", "Enable OSPF on a network").kid(
                CNode::param(ParamKind::Ipv4, "net", "Network address").kid(
                    CNode::param(ParamKind::Wildcard, "wildcard", "Wildcard bits")
                        .run(cmd::ospf_network),
                ),
            ),
            CNode::lit("undo", "Negate an area setting").kid(
                CNode::lit("network", "Remove an OSPF network statement").kid(
                    CNode::param(ParamKind::Ipv4, "net", "Network address").kid(
                        CNode::param(ParamKind::Wildcard, "wildcard", "Wildcard bits")
                            .run(cmd::ospf_no_network),
                    ),
                ),
            ),
            display_branch(),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        bgp: vec![
            CNode::lit("peer", "Configure a BGP peer").kid(
                CNode::param(ParamKind::Ipv4, "ip", "Peer IP address")
                    .kid(CNode::lit("as-number", "Peer AS number").kid(
                        CNode::param(ParamKind::Number, "asn", "Remote AS").run(cmd::bgp_neighbor),
                    ))
                    .kid(
                        CNode::lit("route-policy", "Apply a route policy").kid(
                            CNode::param(ParamKind::Word, "policy", "Route policy name").kid(
                                CNode::param(ParamKind::Word, "dir", "import | export")
                                    .run(cmd::bgp_peer_policy),
                            ),
                        ),
                    ),
            ),
            CNode::lit("network", "Advertise a network").kid(
                CNode::param(ParamKind::Ipv4, "net", "Network address")
                    .kid(
                        CNode::lit("mask", "Subnet mask").kid(
                            CNode::param(ParamKind::DottedMask, "mask", "Subnet mask")
                                .run(cmd::bgp_network),
                        ),
                    )
                    .kid(
                        CNode::param(ParamKind::DottedMask, "mask", "Subnet mask")
                            .run(cmd::bgp_network),
                    ),
            ),
            CNode::lit("undo", "Negate a BGP setting")
                .kid(
                    CNode::lit("peer", "Remove a BGP peer or its policy").kid(
                        CNode::param(ParamKind::Ipv4, "ip", "Peer IP address")
                            .run(cmd::bgp_no_neighbor)
                            .kid(
                                CNode::lit("route-policy", "Remove a peer route policy").kid(
                                    CNode::param(ParamKind::Word, "policy", "Route policy name")
                                        .kid(
                                            CNode::param(ParamKind::Word, "dir", "import | export")
                                                .run(cmd::bgp_no_peer_policy),
                                        ),
                                ),
                            ),
                    ),
                )
                .kid(
                    CNode::lit("network", "Withdraw an advertised network").kid(
                        CNode::param(ParamKind::Ipv4, "net", "Network address")
                            .kid(
                                CNode::lit("mask", "Subnet mask").kid(
                                    CNode::param(ParamKind::DottedMask, "mask", "Subnet mask")
                                        .run(cmd::bgp_no_network),
                                ),
                            )
                            .kid(
                                CNode::param(ParamKind::DottedMask, "mask", "Subnet mask")
                                    .run(cmd::bgp_no_network),
                            ),
                    ),
                ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        isis: vec![
            CNode::lit("network-entity", "Set the Network Entity Title").kid(
                CNode::param(ParamKind::Word, "net", "e.g. 49.0001.0000.0000.0001.00")
                    .run(cmd::isis_net),
            ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        route_policy: vec![
            CNode::lit("if-match", "Define a match criterion").kid(
                CNode::lit("acl", "Match an ACL").kid(
                    CNode::param(ParamKind::Number, "acl", "ACL number")
                        .run(cmd::route_policy_match_acl),
                ),
            ),
            CNode::lit("apply", "Set route attributes").kid(
                CNode::lit("local-preference", "BGP local preference").kid(
                    CNode::param(ParamKind::Number, "pref", "Local preference value")
                        .run(cmd::route_policy_set_local_pref),
                ),
            ),
            CNode::lit("undo", "Negate a route policy setting")
                .kid(
                    CNode::lit("if-match", "Remove a match criterion")
                        .run(cmd::route_policy_no_match)
                        .kid(
                            CNode::lit("acl", "Remove the ACL match")
                                .run(cmd::route_policy_no_match),
                        ),
                )
                .kid(
                    CNode::lit("apply", "Remove applied attributes")
                        .run(cmd::route_policy_no_apply)
                        .kid(
                            CNode::lit("local-preference", "Remove local preference")
                                .run(cmd::route_policy_no_apply),
                        ),
                ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        zone: vec![
            CNode::lit("add", "Add an interface to the zone").kid(
                CNode::lit("interface", "Interface").kid(
                    CNode::param(ParamKind::IfName, "if", "e.g. GigabitEthernet0/0/0")
                        .run(cmd::security_zone_add_if),
                ),
            ),
            // 阶段 6A 基线：`undo add interface <if>` 把接口移出区域（V5）。
            CNode::lit("undo", "Negate a zone setting").kid(
                CNode::lit("add", "Remove an interface from the zone").kid(
                    CNode::lit("interface", "Interface").kid(
                        CNode::param(ParamKind::IfName, "if", "e.g. GigabitEthernet0/0/0")
                            .run(cmd::security_zone_no_add_if),
                    ),
                ),
            ),
            // Comware 的 import interface 不进入 VRP 树。
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        security_policy: vec![
            CNode::lit("rule", "Security policy rule")
                .kid(
                    CNode::lit("name", "Rule name").kid(
                        CNode::param(ParamKind::Word, "name", "Rule name")
                            .run(cmd::security_rule_enter),
                    ),
                )
                // 阶段 6A 基线：`rule move <name1> { before | after } <name2>`（V7）。
                .kid(
                    CNode::lit("move", "Move a security policy rule").kid(
                        CNode::param(ParamKind::Word, "from", "Rule to move").kid(
                            CNode::param(ParamKind::Word, "pos", "before | after").kid(
                                CNode::param(ParamKind::Word, "to", "Reference rule")
                                    .run(cmd::security_rule_move),
                            ),
                        ),
                    ),
                ),
            // 阶段 6A 基线：`undo rule name <name>` 删除规则。
            CNode::lit("undo", "Negate a security policy setting").kid(
                CNode::lit("rule", "Security policy rule").kid(
                    CNode::lit("name", "Rule name").kid(
                        CNode::param(ParamKind::Word, "name", "Rule name")
                            .run(cmd::security_rule_delete),
                    ),
                ),
            ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        srv6_policy: vec![
            CNode::lit("segment-list", "Segment list in traversal order").kid(
                CNode::param(ParamKind::WordList, "segments", "SIDs in traversal order")
                    .run(cmd::srv6_policy_segment_list),
            ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        security_rule: vec![
            CNode::lit("source-zone", "Source zone").kid(
                CNode::param(ParamKind::Word, "src", "Source zone name")
                    .run(cmd::security_rule_source),
            ),
            CNode::lit("destination-zone", "Destination zone").kid(
                CNode::param(ParamKind::Word, "dst", "Destination zone name")
                    .run(cmd::security_rule_destination),
            ),
            CNode::lit("action", "Policy action").kid(
                CNode::param(ParamKind::Word, "action", "permit | deny").run(cmd::security_action),
            ),
            // 阶段 6A 基线：规则视图 enable / disable（V7，缺省启用）。
            CNode::lit("enable", "Enable this security policy rule").run(cmd::security_rule_enable),
            CNode::lit("disable", "Disable this security policy rule")
                .run(cmd::security_rule_disable),
            // 否定形式：清空匹配条件。
            CNode::lit("undo", "Negate a rule condition")
                .kid(
                    CNode::lit("source-zone", "Remove the source zone")
                        .run(cmd::security_rule_no_source),
                )
                .kid(
                    CNode::lit("destination-zone", "Remove the destination zone")
                        .run(cmd::security_rule_no_destination),
                )
                .kid(
                    CNode::lit("action", "Reset the policy action")
                        .run(cmd::security_rule_no_action),
                ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
        ipsec: vec![
            CNode::lit("local-subnet", "Local protected subnet").kid(
                CNode::param(ParamKind::Ipv4, "net", "Network").kid(
                    CNode::param(ParamKind::PrefixLen, "len", "Prefix length")
                        .run(cmd::ipsec_local_subnet),
                ),
            ),
            CNode::lit("remote-subnet", "Remote protected subnet").kid(
                CNode::param(ParamKind::Ipv4, "net", "Network").kid(
                    CNode::param(ParamKind::PrefixLen, "len", "Prefix length")
                        .run(cmd::ipsec_remote_subnet),
                ),
            ),
            CNode::lit("quit", "Quit from the current view").run(h_quit),
            CNode::lit("return", "Return to the user view").run(h_return),
        ],
    }
}
