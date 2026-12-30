use notify_rust::Notification;

#[allow(dead_code)]
pub struct Notif;

#[allow(dead_code)]
impl Notif {
    pub fn send(head: &'static str, body: String) -> std::io::Result<()> {
        Notification::new()
            .summary(head)
            .body(&body)
            .appname("AEON")
            .show()
            .map(|_| ())
            .map_err(|error| std::io::Error::other(error.to_string()))
    }
}
