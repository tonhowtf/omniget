use ring::digest::{Context, SHA1_FOR_LEGACY_USE_ONLY};

pub trait ISha1 {
    fn new() -> Self;
    fn update(&mut self, buf: &[u8]);
    fn finish(self) -> [u8; 20];
}

pub struct Sha1 {
    ctx: Context,
}

impl ISha1 for Sha1 {
    fn new() -> Self {
        Self {
            ctx: Context::new(&SHA1_FOR_LEGACY_USE_ONLY),
        }
    }

    fn update(&mut self, buf: &[u8]) {
        self.ctx.update(buf);
    }

    fn finish(self) -> [u8; 20] {
        let digest = self.ctx.finish();
        let mut out = [0u8; 20];
        out.copy_from_slice(digest.as_ref());
        out
    }
}
