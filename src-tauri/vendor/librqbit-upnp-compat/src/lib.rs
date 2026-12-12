// WHY: librqbit 8 calls the two-argument constructor. Remove this adapter on the move to 9.
pub struct UpnpPortForwarder(upnp::UpnpPortForwarder);

impl UpnpPortForwarder {
    pub fn new(
        ports: Vec<u16>,
        opts: Option<upnp::UpnpPortForwarderOptions>,
    ) -> anyhow::Result<Self> {
        upnp::UpnpPortForwarder::new(ports, opts, None).map(Self)
    }

    pub async fn run_forever(self) -> ! {
        self.0.run_forever().await
    }
}
