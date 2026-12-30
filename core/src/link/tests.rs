    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn lan_ipv4_ranking_excludes_loopback_link_local_and_demotes_cgnat() {
        assert_eq!(mdns::rank_ipv4(Ipv4Addr::new(127, 0, 0, 1)), None);
        assert_eq!(mdns::rank_ipv4(Ipv4Addr::new(169, 254, 10, 2)), None);
        assert_eq!(mdns::rank_ipv4(Ipv4Addr::new(192, 168, 1, 20)).map(|(r, _)| r), Some(0));
        assert_eq!(mdns::rank_ipv4(Ipv4Addr::new(10, 106, 52, 188)).map(|(r, _)| r), Some(1));
        assert_eq!(mdns::rank_ipv4(Ipv4Addr::new(100, 74, 68, 119)).map(|(r, _)| r), Some(3));
    }

    #[test]
    fn effective_profile_name_prefers_prefs_then_field() {
        let mut s = AppSettings::default();
        s.profile_name = "Fallback".into();
        assert_eq!(effective_profile_name(&s), "Fallback");
        pref_set(&mut s, &["profile", "name"], json!("Kuldip"));
        assert_eq!(effective_profile_name(&s), "Kuldip");
    }

    #[test]
    fn detects_avatar_mime_and_extension() {
        assert_eq!(avatar_mime_from_bytes(&[0x89, b'P', b'N', b'G', 0, 0]), ("image/png", "png"));
        assert_eq!(avatar_mime_from_bytes(b"RIFF1234WEBP...."), ("image/webp", "webp"));
        assert_eq!(avatar_mime_from_bytes(&[0xFF, 0xD8, 0xFF]), ("image/jpeg", "jpg"));
    }

    #[test]
    fn parses_linux_default_gateway_skipping_virtual_ifaces() {
        let route = "\
Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT
tailscale0\t00000000\t01000064\t0003\t0\t0\t10\t00000000\t0\t0\t0
wlo1\t00000000\t0F346A0A\t0003\t0\t0\t600\t00000000\t0\t0\t0
wlo1\t00346A0A\t00000000\t0001\t0\t0\t600\t00FFFFFF\t0\t0\t0
";
        assert_eq!(parse_proc_net_route_gateway(route), Some(Ipv4Addr::new(10, 106, 52, 15)));
    }
