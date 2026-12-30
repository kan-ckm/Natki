// stands in for cipher.rs where there is no js engine, it never finds a way to decipher

pub struct PlayerCipher;

impl PlayerCipher {
    pub fn from_player_js(_js: &str) -> Self {
        Self
    }

    pub fn has_sig(&self) -> bool {
        false
    }

    pub fn has_n(&self) -> bool {
        false
    }

    pub fn diagnostic(&self) -> String {
        "no js engine in this build".to_string()
    }

    pub fn resolve_format_url(&self, _direct_url: Option<&str>, _cipher_param: Option<&str>) -> Result<String, String> {
        Err(self.diagnostic())
    }
}
