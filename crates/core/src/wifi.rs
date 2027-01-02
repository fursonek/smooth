//! signing in to wireless networks, in the words Windows keeps it in
use std::fmt;

/// what somebody types to get into a network
#[derive(Clone, Default, PartialEq)]
pub struct Login {
    /// empty: the network only has a password
    pub user: String,
    pub password: String,
}
impl fmt::Debug for Login {
    /// neither of them is for anybody else to read
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Login")
    }
}

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// how a name and a password are sent, which is encrypted either way
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// PEAP with MSCHAPv2, which companies and schools mostly want
    Peap,
    /// TTLS with MSCHAPv2, which is the one of Passpoint
    Ttls,
}

macro_rules! sign_in {
    ($type:literal, $author:literal, $($config:literal),+) => {
        concat!(
            r#"<OneX xmlns="http://www.microsoft.com/networking/OneX/v1"><authMode>user</authMode><EAPConfig>"#,
            r#"<EapHostConfig xmlns="http://www.microsoft.com/provisioning/EapHostConfig"><EapMethod>"#,
            r#"<Type xmlns="http://www.microsoft.com/provisioning/EapCommon">"#, $type, r#"</Type>"#,
            r#"<VendorId xmlns="http://www.microsoft.com/provisioning/EapCommon">0</VendorId>"#,
            r#"<VendorType xmlns="http://www.microsoft.com/provisioning/EapCommon">0</VendorType>"#,
            r#"<AuthorId xmlns="http://www.microsoft.com/provisioning/EapCommon">"#, $author, r#"</AuthorId></EapMethod>"#,
            r#"<Config xmlns="http://www.microsoft.com/provisioning/EapHostConfig">"#,
            $($config,)+
            r#"</Config></EapHostConfig></EAPConfig></OneX>"#
        )
    };
}
const PEAP: &str = sign_in!(
    "25",
    "0",
    r#"<Eap xmlns="http://www.microsoft.com/provisioning/BaseEapConnectionPropertiesV1"><Type>25</Type>"#,
    r#"<EapType xmlns="http://www.microsoft.com/provisioning/MsPeapConnectionPropertiesV1"><ServerValidation>"#,
    r#"<DisableUserPromptForServerValidation>false</DisableUserPromptForServerValidation><ServerNames></ServerNames>"#,
    r#"</ServerValidation><FastReconnect>true</FastReconnect><InnerEapOptional>false</InnerEapOptional>"#,
    r#"<Eap xmlns="http://www.microsoft.com/provisioning/BaseEapConnectionPropertiesV1"><Type>26</Type>"#,
    r#"<EapType xmlns="http://www.microsoft.com/provisioning/MsChapV2ConnectionPropertiesV1">"#,
    r#"<UseWinLogonCredentials>false</UseWinLogonCredentials></EapType></Eap>"#,
    r#"<EnableQuarantineChecks>false</EnableQuarantineChecks><RequireCryptoBinding>false</RequireCryptoBinding><PeapExtensions>"#,
    r#"<PerformServerValidation xmlns="http://www.microsoft.com/provisioning/MsPeapConnectionPropertiesV2">true</PerformServerValidation>"#,
    r#"<AcceptServerName xmlns="http://www.microsoft.com/provisioning/MsPeapConnectionPropertiesV2">true</AcceptServerName>"#,
    r#"<PeapExtensionsV2 xmlns="http://www.microsoft.com/provisioning/MsPeapConnectionPropertiesV2">"#,
    r#"<AllowPromptingWhenServerCANotFound xmlns="http://www.microsoft.com/provisioning/MsPeapConnectionPropertiesV3">true</AllowPromptingWhenServerCANotFound>"#,
    r#"</PeapExtensionsV2></PeapExtensions></EapType></Eap>"#
);
const TTLS: &str = sign_in!(
    "21",
    "311",
    r#"<EapTtls xmlns="http://www.microsoft.com/provisioning/EapTtlsConnectionPropertiesV1"><ServerValidation>"#,
    r#"<ServerNames></ServerNames><DisablePrompt>false</DisablePrompt></ServerValidation>"#,
    r#"<Phase2Authentication><MSCHAPv2Authentication><UseWinlogonCredentials>false</UseWinlogonCredentials></MSCHAPv2Authentication></Phase2Authentication>"#,
    r#"<Phase1Identity>{}</Phase1Identity></EapTtls>"#
);
/// the part of a profile that says how to sign in with a name and a password, as Windows writes it (the network has to prove who
/// it is, and Windows asks somebody before it trusts one it does not know)
pub fn sign_in(m: Method, user: &str) -> String {
    match (m, user.trim().rsplit_once('@')) {
        (Method::Peap, _) => PEAP.into(),
        // Everybody around can read what is sent first, and the provider is all that has to be known by then
        (Method::Ttls, Some((_, provider))) if !provider.is_empty() => {
            TTLS.replace("{}", &format!("<IdentityPrivacy>true</IdentityPrivacy><AnonymousIdentity>anonymous@{}</AnonymousIdentity>", escape(provider)))
        }
        (Method::Ttls, _) => TTLS.replace("{}", "<IdentityPrivacy>false</IdentityPrivacy>"),
    }
}

/// name and password for a network with such a profile
pub fn credentials(l: &Login, m: Method) -> String {
    let whole = l.user.trim();
    let password = escape(&l.password);
    let (kind, author, inside) = match m {
        Method::Peap => {
            // Companies write DOMAIN\name, everybody else has just a name or something like an address
            let (domain, user) = whole.split_once('\\').unwrap_or(("", whole));
            let domain = if domain.is_empty() { String::new() } else { format!("<MsChapV2:LogonDomain>{}</MsChapV2:LogonDomain>", escape(domain)) };
            let inside = [
                r#"<Credentials xmlns:baseEap="http://www.microsoft.com/provisioning/BaseEapUserPropertiesV1" "#,
                r#"xmlns:MsPeap="http://www.microsoft.com/provisioning/MsPeapUserPropertiesV1" xmlns:MsChapV2="http://www.microsoft.com/provisioning/MsChapV2UserPropertiesV1">"#,
                // This name is sent before the rest is encrypted
                r#"<baseEap:Eap><baseEap:Type>25</baseEap:Type><MsPeap:EapType>"#,
                &format!("<MsPeap:RoutingIdentity>{}</MsPeap:RoutingIdentity>", escape(whole)),
                r#"<baseEap:Eap><baseEap:Type>26</baseEap:Type><MsChapV2:EapType>"#,
                &format!("<MsChapV2:Username>{}</MsChapV2:Username><MsChapV2:Password>{password}</MsChapV2:Password>{domain}", escape(user)),
                r#"</MsChapV2:EapType></baseEap:Eap></MsPeap:EapType></baseEap:Eap>"#,
            ];
            (25, 0, inside.concat())
        }
        Method::Ttls => {
            let inside = [
                r#"<Credentials><EapTtls xmlns="http://www.microsoft.com/provisioning/EapTtlsUserPropertiesV1">"#,
                &format!("<Username>{}</Username><Password>{password}</Password></EapTtls>", escape(whole)),
            ];
            (21, 311, inside.concat())
        }
    };
    [
        r#"<?xml version="1.0"?><EapHostUserCredentials xmlns="http://www.microsoft.com/provisioning/EapHostUserCredentials" "#,
        r#"xmlns:eapCommon="http://www.microsoft.com/provisioning/EapCommon" xmlns:baseEap="http://www.microsoft.com/provisioning/BaseEapMethodUserCredentials">"#,
        &format!("<EapMethod><eapCommon:Type>{kind}</eapCommon:Type><eapCommon:AuthorId>{author}</eapCommon:AuthorId></EapMethod>"),
        &inside,
        "</Credentials></EapHostUserCredentials>",
    ]
    .concat()
}

/// how does a saved network take a name and a password? (None: it wants a certificate, a SIM card, or whatever somebody has
/// signed in to Windows with)
pub fn takes_login(profile: &str) -> Option<Method> {
    let has = |part: &str| profile.contains(part);
    // The method on the outside, and the one inside of it
    if has(r#"/EapCommon">25</Type>"#) {
        (has("<Type>26</Type>") && has("<UseWinLogonCredentials>false<")).then_some(Method::Peap)
    } else if has(r#"/EapCommon">21</Type>"#) {
        let plain = ["PAP", "CHAP", "MSCHAP", "MSCHAPv2"].iter().any(|m| has(&format!("<{m}Authentication")));
        (plain && !has("<UseWinlogonCredentials>true<")).then_some(Method::Ttls)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn login(user: &str, password: &str) -> Login {
        Login { user: user.into(), password: password.into() }
    }

    #[test]
    fn no_network_is_trusted_unasked() {
        let peap = [
            "<DisableUserPromptForServerValidation>false<",
            "PropertiesV2\">true</PerformServerValidation>",
            "PropertiesV3\">true</AllowPromptingWhenServerCANotFound>",
            // Not the password of Windows either
            "<UseWinLogonCredentials>false<",
        ];
        let ttls = ["<ServerValidation>", "<DisablePrompt>false<", "<UseWinlogonCredentials>false<"];
        for (method, parts) in [(Method::Peap, &peap[..]), (Method::Ttls, &ttls)] {
            let s = sign_in(method, "anna@example.com");
            for part in parts {
                assert!(s.contains(part), "{method:?}: {part}");
            }
            assert!(!s.contains("TrustedRootCA"), "nobody has said yet whom to trust");
        }
    }

    #[test]
    fn a_domain_is_told_apart_from_the_name() {
        let c = credentials(&login("OFFICE\\anna", "secret"), Method::Peap);
        assert!(c.contains("<MsChapV2:Username>anna<") && c.contains("<MsChapV2:LogonDomain>OFFICE<"), "{c}");
        assert!(c.contains("<MsPeap:RoutingIdentity>OFFICE\\anna<"), "whoever is asked needs all of it: {c}");
        for plain in ["anna", " anna@example.com ", "\\anna"] {
            let c = credentials(&login(plain, "secret"), Method::Peap);
            let name = plain.trim().trim_start_matches('\\');
            assert!(c.contains(&format!("<MsChapV2:Username>{name}<")) && !c.contains("LogonDomain"), "{c}");
        }
    }

    #[test]
    fn a_passpoint_network_hears_only_of_the_provider_at_first() {
        let s = sign_in(Method::Ttls, " anna@example.com ");
        assert!(s.contains("<IdentityPrivacy>true</IdentityPrivacy><AnonymousIdentity>anonymous@example.com</AnonymousIdentity>") && !s.contains("anna"), "{s}");
        assert!(sign_in(Method::Ttls, "a@b<c>").contains(">anonymous@b&lt;c&gt;<"));
        for nowhere in ["anna", "anna@", ""] {
            assert!(sign_in(Method::Ttls, nowhere).contains("<IdentityPrivacy>false</IdentityPrivacy></Phase1Identity>"), "nobody else could be asked: {nowhere}");
        }
    }

    #[test]
    fn passpoint_gets_the_whole_name() {
        let c = credentials(&login(" anna@example.com ", "secret"), Method::Ttls);
        assert!(c.contains("<eapCommon:Type>21<") && c.contains("<Username>anna@example.com</Username><Password>secret</Password>"), "{c}");
    }

    #[test]
    fn nothing_typed_can_break_the_credentials() {
        for method in [Method::Peap, Method::Ttls] {
            let c = credentials(&login("a<b>&\"c", " p&<w\"> "), method);
            assert!(c.contains("Username>a&lt;b&gt;&amp;&quot;c</"), "{c}");
            assert!(c.contains("Password> p&amp;&lt;w&quot;&gt; </"), "spaces belong to a password: {c}");
        }
    }

    #[test]
    fn what_was_typed_stays_out_of_reports() {
        assert_eq!(format!("{:?}", login("anna", "secret")), "Login");
    }

    #[test]
    fn only_some_saved_networks_take_a_login() {
        let takes = |method, from: &str, to: &str| {
            let s = sign_in(method, "anna");
            assert!(s.contains(from), "{from}");
            takes_login(&s.replace(from, to))
        };
        for method in [Method::Peap, Method::Ttls] {
            assert_eq!(takes_login(&sign_in(method, "anna@example.com")), Some(method));
        }
        assert_eq!(takes(Method::Peap, "<UseWinLogonCredentials>false", "<UseWinLogonCredentials>true"), None, "signs in by itself");
        assert_eq!(takes(Method::Ttls, "<UseWinlogonCredentials>false", "<UseWinlogonCredentials>true"), None, "this one too");
        assert_eq!(takes(Method::Peap, "<Type>26<", "<Type>13<"), None, "a certificate inside");
        assert_eq!(takes(Method::Peap, "EapCommon\">25<", "EapCommon\">13<"), None, "nothing but a certificate");
        assert_eq!(takes(Method::Ttls, "EapCommon\">21<", "EapCommon\">18<"), None, "a SIM card");
        let chap = "<MSCHAPv2Authentication><UseWinlogonCredentials>false</UseWinlogonCredentials></MSCHAPv2Authentication>";
        assert_eq!(takes(Method::Ttls, chap, "<PAPAuthentication/>"), Some(Method::Ttls), "schools like this one");
        assert_eq!(takes(Method::Ttls, chap, "<Eap><Type>13</Type></Eap>"), None);
        assert_eq!(takes_login("<sharedKey><keyType>passPhrase</keyType></sharedKey>"), None);
    }
}
