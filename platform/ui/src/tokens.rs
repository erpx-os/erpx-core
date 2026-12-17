pub const TOKENS_CSS: &str = include_str!("components/tokens.css");

#[cfg(test)]
mod tests {
    use super::TOKENS_CSS;

    fn count(name: &str) -> usize {
        TOKENS_CSS.matches(name).count()
    }

    #[test]
    fn themed_tokens_defined_in_light_dark_and_system() {
        for name in [
            "--ui-ink:",
            "--ui-ink-strong:",
            "--ui-muted:",
            "--ui-muted-2:",
            "--ui-card:",
            "--ui-card-2:",
            "--ui-line:",
            "--ui-line-strong:",
            "--ui-brand:",
            "--ui-brand-strong:",
            "--ui-brand-soft:",
            "--ui-brand-glow:",
            "--ui-red:",
            "--ui-red-soft:",
            "--ui-green:",
            "--ui-green-soft:",
            "--ui-blue:",
            "--ui-blue-soft:",
            "--ui-teal:",
            "--ui-teal-soft:",
            "--ui-violet:",
            "--ui-violet-soft:",
            "--ui-amber:",
            "--ui-amber-soft:",
            "--ui-warm:",
            "--ui-paper:",
            "--ui-bg:",
            "--ui-control-border:",
            "--ui-on-brand:",
            "--ui-shadow-sm:",
            "--ui-shadow-md:",
            "--ui-shadow-menu:",
            "--ui-focus-ring-color:",
        ] {
            assert_eq!(count(name), 3, "{name}");
        }
    }

    #[test]
    fn root_tokens_defined_once() {
        for name in [
            "--ui-font-sans:",
            "--ui-font-mono:",
            "--ui-type-page:",
            "--ui-type-section:",
            "--ui-type-card:",
            "--ui-type-body:",
            "--ui-type-meta:",
            "--ui-font-size-sm:",
            "--ui-font-size-md:",
            "--ui-font-size-lg:",
            "--ui-space-1:",
            "--ui-space-2:",
            "--ui-space-3:",
            "--ui-space-4:",
            "--ui-space-5:",
            "--ui-space-6:",
            "--ui-space-8:",
            "--ui-space-10:",
            "--ui-radius-sm:",
            "--ui-radius-md:",
            "--ui-radius-lg:",
            "--ui-radius-xl:",
            "--ui-control-height:",
            "--ui-control-height-compact:",
            "--ui-control-height-spacious:",
            "--ui-content-max:",
            "--ui-motion-fast:",
            "--ui-motion-normal:",
            "--ui-ease-standard:",
            "--ui-focus-ring:",
        ] {
            assert_eq!(count(name), 1, "{name}");
        }
    }

    #[test]
    fn shared_token_values_match_product_fallbacks() {
        for value in [
            "--ui-bg: #f2f5f8;",
            "--ui-bg: #151a21;",
            "--ui-focus-ring-color: #2f69f5;",
            "--ui-focus-ring-color: #78a2ff;",
            "--ui-focus-ring: 0 0 0 3px var(--ui-brand-glow);",
            "--ui-font-size-sm: .875rem;",
            "--ui-font-size-md: 1rem;",
            "--ui-font-size-lg: 1.125rem;",
            "--ui-shadow-menu: 0 8px 24px #0002;",
            "--ui-control-height: 44px;",
            "--ui-ink: #3e4a59;",
            "--ui-ink: #d5dee9;",
            "--ui-muted: #586577;",
            "--ui-muted: #bac5d2;",
            "--ui-card: #fff;",
            "--ui-card: #252d37;",
            "--ui-line: #dce2e9;",
            "--ui-line: #46515e;",
            "--ui-brand: #2f69f5;",
            "--ui-brand: #78a2ff;",
            "--ui-red: #a43f39;",
            "--ui-red: #f1aaa0;",
            "--ui-green: #306746;",
            "--ui-green: #afd5b7;",
            "--ui-blue-soft: #edf2fb;",
            "--ui-blue-soft: #263448;",
            "--ui-on-brand: #ffffff;",
            "--ui-on-brand: #1b233a;",
        ] {
            assert!(TOKENS_CSS.contains(value), "{value}");
        }
    }

    #[test]
    fn reduced_motion_guard_present_and_balanced() {
        let guard = TOKENS_CSS
            .find("@media (prefers-reduced-motion: reduce)")
            .expect("reduced-motion guard");
        let body = &TOKENS_CSS[guard..];
        for value in [
            "animation-duration: .01ms !important;",
            "animation-delay: 0ms !important;",
            "animation-iteration-count: 1 !important;",
            "transition-duration: .01ms !important;",
            "scroll-behavior: auto !important;",
        ] {
            assert!(body.contains(value), "{value}");
        }
        assert_eq!(body.matches('{').count(), body.matches('}').count());
        assert_eq!(
            TOKENS_CSS.matches('{').count(),
            TOKENS_CSS.matches('}').count()
        );
    }

    #[test]
    fn tokens_css_embeds_at_compile_time() {
        assert!(TOKENS_CSS.starts_with(":root {"));
        assert!(TOKENS_CSS.contains("color-scheme: light;"));
        assert!(TOKENS_CSS.contains("color-scheme: dark;"));
    }
}
