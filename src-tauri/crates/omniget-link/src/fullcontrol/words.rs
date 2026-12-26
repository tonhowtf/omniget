use super::{code, Viewer};

pub const TITLE: &str = "OmniGet Full Control";

struct Words {
    language: &'static str,
    ask: &'static str,
    check: &'static str,
    failed: &'static str,
}

const ALL: [Words; 12] = [
    Words {
        language: "en",
        ask: "These computers will control this one completely, including the lock screen, the sign-in screen and administrator windows:",
        check: "Only on your local network. OmniGet is also allowed through the Windows firewall for this network.\n\nCompare each code with the one OmniGet shows on that computer. Allow?",
        failed: "Full control could not be changed.",
    },
    Words {
        language: "pt",
        ask: "Estes computadores vão controlar este por completo, inclusive a tela de bloqueio, a tela de entrada e as janelas de administrador:",
        check: "Só pela sua rede local. O OmniGet também passa a ser aceito pelo firewall do Windows nesta rede.\n\nCompare cada código com o que o OmniGet mostra naquele computador. Permitir?",
        failed: "Não foi possível mudar o controle total.",
    },
    Words {
        language: "es",
        ask: "Estos equipos controlarán este por completo, incluidas la pantalla de bloqueo, la de inicio de sesión y las ventanas de administrador:",
        check: "Solo en tu red local. OmniGet también queda permitido en el firewall de Windows para esta red.\n\nCompara cada código con el que muestra OmniGet en ese equipo. ¿Permitir?",
        failed: "No se pudo cambiar el control total.",
    },
    Words {
        language: "fr",
        ask: "Ces ordinateurs contrôleront entièrement celui-ci, y compris l’écran de verrouillage, l’écran de connexion et les fenêtres d’administrateur :",
        check: "Uniquement sur votre réseau local. OmniGet est aussi autorisé dans le pare-feu Windows pour ce réseau.\n\nComparez chaque code avec celui qu’OmniGet affiche sur cet ordinateur. Autoriser ?",
        failed: "Impossible de modifier le contrôle total.",
    },
    Words {
        language: "it",
        ask: "Questi computer controlleranno completamente questo, comprese la schermata di blocco, quella di accesso e le finestre di amministratore:",
        check: "Solo sulla tua rete locale. OmniGet viene anche consentito nel firewall di Windows per questa rete.\n\nConfronta ogni codice con quello che OmniGet mostra su quel computer. Consentire?",
        failed: "Impossibile modificare il controllo totale.",
    },
    Words {
        language: "el",
        ask: "Αυτοί οι υπολογιστές θα ελέγχουν πλήρως αυτόν εδώ, μαζί με την οθόνη κλειδώματος, την οθόνη σύνδεσης και τα παράθυρα διαχειριστή:",
        check: "Μόνο στο τοπικό σας δίκτυο. Το OmniGet επιτρέπεται επίσης στο τείχος προστασίας των Windows για αυτό το δίκτυο.\n\nΣυγκρίνετε κάθε κωδικό με αυτόν που δείχνει το OmniGet σε εκείνον τον υπολογιστή. Να επιτραπεί;",
        failed: "Δεν ήταν δυνατή η αλλαγή του πλήρους ελέγχου.",
    },
    Words {
        language: "ru",
        ask: "Эти компьютеры смогут полностью управлять этим, включая экран блокировки, экран входа и окна администратора:",
        check: "Только в вашей локальной сети. OmniGet также будет разрешён в брандмауэре Windows для этой сети.\n\nСравните каждый код с тем, который OmniGet показывает на том компьютере. Разрешить?",
        failed: "Не удалось изменить полный контроль.",
    },
    Words {
        language: "fa",
        ask: "این رایانه‌ها این رایانه را به‌طور کامل کنترل می‌کنند، از جمله صفحهٔ قفل، صفحهٔ ورود و پنجره‌های مدیر:",
        check: "فقط در شبکهٔ محلی شما. OmniGet برای این شبکه در دیوار آتش ویندوز هم مجاز می‌شود.\n\nهر کد را با کدی که OmniGet روی آن رایانه نشان می‌دهد مقایسه کنید. اجازه می‌دهید؟",
        failed: "تغییر کنترل کامل ممکن نشد.",
    },
    Words {
        language: "ja",
        ask: "次のコンピューターは、ロック画面、サインイン画面、管理者のウィンドウを含めて、このコンピューターを完全に操作できるようになります:",
        check: "ローカルネットワーク内だけです。このネットワークでは OmniGet が Windows ファイアウォールでも許可されます。\n\n各コードを、そのコンピューターの OmniGet に表示されるコードと見比べてください。許可しますか?",
        failed: "フルコントロールを変更できませんでした。",
    },
    Words {
        language: "lo",
        ask: "ຄອມພິວເຕີເຫຼົ່ານີ້ຈະຄວບຄຸມເຄື່ອງນີ້ໄດ້ທັງໝົດ ລວມທັງໜ້າຈໍລັອກ ໜ້າຈໍເຂົ້າສູ່ລະບົບ ແລະ ໜ້າຕ່າງຜູ້ດູແລລະບົບ:",
        check: "ສະເພາະໃນເຄືອຂ່າຍທ້ອງຖິ່ນຂອງທ່ານ. OmniGet ຈະໄດ້ຮັບອະນຸຍາດໃນໄຟວໍ Windows ສຳລັບເຄືອຂ່າຍນີ້ນຳ.\n\nປຽບທຽບແຕ່ລະລະຫັດກັບລະຫັດທີ່ OmniGet ສະແດງຢູ່ເຄື່ອງນັ້ນ. ອະນຸຍາດບໍ?",
        failed: "ບໍ່ສາມາດປ່ຽນການຄວບຄຸມເຕັມຮູບແບບໄດ້.",
    },
    Words {
        language: "zh",
        ask: "以下电脑将可以完全控制本机，包括锁屏界面、登录界面和管理员窗口：",
        check: "仅限您的本地网络。OmniGet 也会在此网络的 Windows 防火墙中被允许。\n\n请将每个代码与那台电脑上 OmniGet 显示的代码进行比对。是否允许？",
        failed: "无法更改完全控制。",
    },
    Words {
        language: "zh-TW",
        ask: "以下電腦將可以完全控制這部電腦，包括鎖定畫面、登入畫面和系統管理員視窗：",
        check: "僅限您的區域網路。OmniGet 也會在此網路的 Windows 防火牆中獲得允許。\n\n請將每個代碼與那部電腦上 OmniGet 顯示的代碼互相比對。要允許嗎？",
        failed: "無法變更完全控制。",
    },
];

fn words(language: &str) -> &'static Words {
    let short = language.split(['-', '_']).next().unwrap_or(language);
    let is = |wanted: &str| ALL.iter().find(|w| w.language.eq_ignore_ascii_case(wanted));
    is(language).or_else(|| is(short)).unwrap_or(&ALL[0])
}

pub fn question(language: &str, viewers: &[Viewer]) -> String {
    let words = words(language);
    let list: Vec<String> = viewers
        .iter()
        .map(|v| format!("\u{2022} {}   {}", v.name, code(&v.pin)))
        .collect();
    format!("{}\n\n{}\n\n{}", words.ask, list.join("\n"), words.check)
}

pub fn failure(language: &str, why: &str) -> String {
    format!("{}\n\n{why}", words(language).failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_of_the_app_asks_in_its_own_words() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../src/lib/i18n");
        let mut languages: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .filter_map(|e| e.unwrap().file_name().into_string().ok())
            .filter_map(|name| name.strip_suffix(".json").map(str::to_string))
            .collect();
        languages.sort();
        let mut known: Vec<&str> = ALL.iter().map(|w| w.language).collect();
        known.sort_unstable();
        assert_eq!(languages, known);
        assert_eq!(words("zh-TW").language, "zh-TW");
        assert_eq!(words("pt-BR").language, "pt");
        assert_eq!(words("xx").language, "en");
    }

    #[test]
    fn the_question_names_every_computer() {
        let viewers = [Viewer {
            pin: omniget_core::core::peer::identity::Identity::generate()
                .unwrap()
                .1
                .pin,
            name: "Mac".into(),
        }];
        let asked = question("en", &viewers);
        assert!(asked.contains("Mac") && asked.contains(&code(&viewers[0].pin)));
    }
}
