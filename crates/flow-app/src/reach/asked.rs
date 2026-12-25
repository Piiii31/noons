//! What the person is asked about each time: what sends, pays, publishes, deletes, signs in or the
//! like. It is known by the words on a button, or by its address. All other work goes ahead.
// shortcut: the usual words of the languages below. In another one a button is not asked about,
// until its words stand here.

use super::apps::alike;
use super::desktop;

/// Each of these makes a press final, wherever it stands in a name. A line or two for a language.
const WORDS: &[&str] = &[
    "send resend buy pay purchase checkout donate bid sell withdraw deposit transfer redeem renew upgrade trial submit publish repost retweet tweet upload confirm approve authorize authorise grant trust",
    "sign signin signup signout login logon logoff logout register passkey subscribe unsubscribe reserve delete remove erase discard overwrite replace revert reset wipe destroy terminate uninstall install deactivate disable revoke merge deploy restart reboot shutdown unfriend",
    // French
    "envoyer envoyez renvoyer acheter achetez achète payer payez commander commandez précommander souscrire souscrivez valider validez confirmer confirmez soumettre publier publiez republier partager partagez répondre répondez transférer transférez virement supprimer supprimez effacer effacez retirer retirez enlever remplacer écraser réinitialiser désinstaller installer installez",
    "abonner abonnez désabonner désabonnez connecter connectez connexion déconnecter déconnexion inscrire inscrivez inscription signer approuver réserver réservez vendre vendez résilier rejoindre rejoignez inviter appeler appelez",
    // Spanish
    "enviar envía envia envíe comprar compra compre pagar paga pague publicar publica publique eliminar elimina elimine borrar borra borre quitar suprimir descartar desinstalar instalar instala transferir reemplazar sobrescribir restablecer confirmar confirma confirme compartir comparte responder responde donar",
    "suscribirse suscribirme suscribir suscríbete suscribete reservar reserva vender vende retirar depositar aprobar autorizar firmar sesión sesion registrarse registrarme regístrate registrate acceder entrar unirse únete llamar invitar contratar",
    // German
    "senden sende absenden versenden verschicken abschicken schicken kaufen kaufe kauf vorbestellen bestellen bestelle bezahlen bezahle zahlen überweisen überweise veröffentlichen veröffentliche posten löschen lösche entfernen entferne installieren installiere deinstallieren hochladen übertragen überschreiben ersetzen verwerfen zurücksetzen bestätigen bestätige teilen spenden",
    "abonnieren abonniere deabonnieren abbestellen buchen reservieren verkaufen auszahlen einzahlen abheben genehmigen freigeben unterschreiben unterzeichnen anmelden anmeldung einloggen abmelden ausloggen registrieren registrierung kündigen stornieren widerrufen beitreten anrufen einladen",
    // Italian
    "invia inviare acquista acquistare comprare pagare ordina ordinare pubblica pubblicare elimina eliminare cancella cancellare rimuovi rimuovere installa installare disinstalla disinstallare trasferisci trasferire sostituisci sovrascrivi scarta ripristina reimposta conferma confermare condividi rispondi dona",
    "iscriviti iscriversi disiscriviti abbonati prenota prenotare vendi vendere preleva deposita approva autorizza firma accedi accesso esci disconnetti registrati registrazione unisciti chiama invita",
    // Portuguese
    "envie encomendar postar excluir exclua apagar apague remover remova deletar descartar instale substituir redefinir compartilhar partilhar doar inscrever inscreva assinar assine sacar aprovar sessão sair cadastrar cadastre registar registe registrar convidar",
    // Dutch
    "verzenden verzend versturen verstuur stuur kopen koop betalen betaal bestel publiceren plaatsen verwijderen verwijder wissen installeren installeer weggooien overschrijven vervangen bevestigen bevestig delen beantwoorden doneren abonneren reserveren verkopen inloggen aanmelden uitloggen afmelden registreren opzeggen indienen goedkeuren overmaken uitnodigen",
    // Polish
    "wyślij wysłać kup kupić zapłać zamów zamawiam opublikuj usuń skasuj zainstaluj odinstaluj prześlij przelej odrzuć zastąp nadpisz potwierdź zatwierdź udostępnij odpowiedz subskrybuj zarezerwuj sprzedaj wypłać wpłać zaloguj wyloguj zarejestruj podpisz dołącz zadzwoń zaproś",
    // Czech
    "odeslat poslat koupit zaplatit objednat publikovat zveřejnit smazat odstranit odebrat nainstalovat odinstalovat nahradit potvrdit sdílet odpovědět odebírat rezervovat prodat přihlásit odhlásit registrovat neukládat",
    // Turkish
    "gönder öde yayınla paylaş sil kaldır onayla yanıtla bağışla katıl kaydol kaydolun kaydetme",
    // Swedish, Danish and Norwegian
    "skicka köp köpa betala beställ beställa publicera radera installera avinstallera ersätt bekräfta dela svara prenumerera boka sälj køb kjøp betal bestil bestill udgiv publiser slet slett fjern bekræft bekreft svar abonner tilmeld",
    // Finnish
    "lähetä osta maksa tilaa julkaise poista asenna vahvista jaa vastaa varaa kirjaudu rekisteröidy",
    // Romanian
    "trimite cumpără plătește comandă publică șterge elimină instalează confirmă distribuie răspunde abonează rezervă conectare autentificare",
    // Hungarian
    "küldés vásárlás megveszem fizetés megrendelés rendelés közzététel törlés eltávolítás telepítés megerősítés megosztás válasz feliratkozás foglalás bejelentkezés kijelentkezés regisztráció",
    // Greek
    "αποστολή αγορά πληρωμή παραγγελία δημοσίευση διαγραφή κατάργηση αφαίρεση εγκατάσταση επιβεβαίωση κοινοποίηση απάντηση εγγραφή κράτηση σύνδεση αποσύνδεση",
    // Russian
    "отправить отправь купить купи оплатить оплати заплатить заказать закажи оформить опубликовать удалить удали стереть установить переустановить заменить сбросить подтвердить подтверждаю поделиться ответить пожертвовать подписаться отписаться подписать забронировать продать вывести пополнить войти вход выйти выход зарегистрироваться регистрация присоединиться вступить позвонить пригласить",
    // Ukrainian
    "надіслати відправити купити придбати оплатити сплатити замовити оформити опублікувати видалити стерти встановити замінити скинути підтвердити поділитися відповісти підписатися відписатися підписати забронювати продати увійти вхід вийти вихід зареєструватися реєстрація приєднатися зателефонувати запросити",
    // Arabic
    "إرسال ارسال أرسل ارسل شراء اشتر اشتري ادفع دفع الدفع اطلب تأكيد تاكيد نشر انشر حذف احذف إزالة ازالة مسح محو تثبيت استبدال مشاركة شارك رد الرد تبرع اشتراك الاشتراك اشترك حجز احجز بيع سحب إيداع دخول الدخول خروج الخروج تسجيل التسجيل سجل توقيع اتصال اتصل انضمام انضم دعوة",
    // Indonesian and Vietnamese
    "kirim beli bayar hapus konfirmasi bagikan balas masuk gửi mua xóa xoá",
];
/// These only as the first word: "Post" is final, and "Next post" is not.
const FIRST: &str = "post order book share reply like dislike follow unfollow call connect join leave vote upvote downvote invite rent request run execute debug antworten suivre";
/// These only as the whole name.
const ALONE: &str = "allow comment autoriser permitir erlauben consenti toestaan разрешить";
/// These only with more behind them: "Cancel" is not final, and "Cancel my order" is.
const CANCELS: &str =
    "cancel annuler annulez annulla cancelar annuleren anuluj zrušit отменить скасувати";
/// These only together.
const TOGETHER: &str = "log in, log on, log out, log off, check out, place order, complete order, finish order, make payment, add funds, add money, top up, create account, close account, continue with, allow access, accept offer, accept invitation, start call, video call, voice call, audio call, go live, shut down, don save, empty trash, empty bin, move trash, move bin, clear history, clear data, clear chat, clear conversation, clear messages, clear cookies, clear everything, \
    passer commande, finaliser commande, créer compte, fermer compte, vider corbeille, mettre corbeille, pas enregistrer, sans enregistrer, continuer avec, j aime, \
    realizar pedido, hacer pedido, finalizar pedido, tramitar pedido, fazer pedido, crear cuenta, cerrar cuenta, criar conta, encerrar conta, vaciar papelera, esvaziar lixeira, no guardar, sin guardar, não salvar, não guardar, sem salvar, sem guardar, finalizar compra, continuar con, continuar com, me gusta, \
    konto erstellen, konto eröffnen, nicht speichern, ohne speichern, papierkorb leeren, papierkorb verschieben, weiter mit, crea account, svuota cestino, sposta cestino, non salvare, senza salvare, continua con, mi piace, \
    account maken, account aanmaken, niet opslaan, zonder opslaan, prullenbak legen, doorgaan met, utwórz konto, załóż konto, nie zapisuj, opróżnij kosz, vytvořit účet, \
    satın al, sipariş ver, siparişi tamamla, giriş yap, oturum aç, oturum kapat, çıkış yap, abone ol, üye ol, kayıt ol, hesap oluştur, ödeme yap, \
    ta bort, logga in, logga ut, skapa konto, spara inte, log ind, log ud, opret konto, gem ikke, logg inn, logg ut, opprett konto, ikke lagre, \
    создать аккаунт, не сохранять, без сохранения, очистить корзину, створити акаунт, не зберігати, очистити кошик, إنشاء حساب, عدم الحفظ, دون حفظ, \
    thanh toán, đặt hàng, đăng nhập, đăng xuất, đăng ký, xác nhận, chia sẻ";
/// These wherever they stand, in languages that write their words together.
const WITHIN: &str = "发送 發送 傳送 送出 购买 購買 支付 付款 下单 下單 提交 结账 結帳 发布 發佈 發布 删除 刪除 移除 卸载 安装 安裝 转账 轉帳 确认 確認 分享 回复 回覆 订阅 訂閱 预订 預訂 登录 登錄 登入 登出 注册 註冊 不保存 不儲存 送信 購入 支払 注文する 注文を 投稿する 公開する 削除 消去 インストール 振込 送金 確定 共有 返信 登録 予約 ログイン サインイン ログアウト 保存しない 보내기 전송 구매 결제 주문하기 게시 삭제 제거 설치 송금 이체 제출 공유 답장 구독 예약 로그인 로그아웃 가입 \
    ส่ง ซื้อ ชำระ จ่าย เผยแพร่ โพสต์ ลบ ยืนยัน แชร์ สมัคร จอง เข้าสู่ระบบ ออกจากระบบ भेजें खरीदें भुगतान हटाएं हटाएँ मिटाएं प्रकाशित पुष्टि सदस्यता लॉग साइन שלח קנה שלם הזמן פרסם מחק הסר התקן אישור שתף השב הירשם התחבר התנתק";
/// What is harmless with one of the words behind it beside it.
const UNLESS: [(&str, &str); 14] = [
    (
        "order",
        "by history details status number summary confirmation tracking",
    ),
    ("book", "of club store shop review reviews"),
    ("share", "price"),
    ("like", "new"),
    ("follow", "up"),
    ("call", "of history log"),
    ("leave", "comment reply review feedback"),
    ("run", "time"),
    ("suivre", "commande colis"),
    ("upload", "date"),
    ("reset", "filter filters zoom view search sort"),
    ("remove", "filter filters"),
    ("merge", "cell cells"),
    ("ordina", "per"),
];

/// Whether two words are the same.
type Same = fn(&str, &str) -> bool;

/// Whether a press with these words sends, pays, deletes, signs in or the like.
pub(super) fn always(words: &str) -> bool {
    finals(words, str::eq)
}

/// Whether a press on words that were read in a picture does that, or agrees to it. There a letter
/// may be taken for another one that looks like it, and two words for one, as in Buynow.
pub(super) fn painted(name: &str, beside: &str) -> bool {
    let same: Same = |one, other| alike(one) == alike(other);
    let joined = |read: &str| {
        let word = alike(read);
        let begins = |one: &str| {
            let rest = word.strip_prefix(&alike(one));
            one.chars().count() > 3 && rest.is_some_and(|rest| rest.chars().count() > 2)
        };
        let now = read.strip_suffix("now");
        now.is_some_and(|one| finals(one, same))
            || WORDS.iter().any(|line| line.split(' ').any(begins))
            || TOGETHER.split(',').any(|pair| alike(pair) == word)
    };
    finals(name, same)
        || agreed(name, beside, same, |beside| painted(beside, ""))
        || split(&small(name).replace('0', "o")).any(joined)
}

fn finals(words: &str, same: Same) -> bool {
    let small = small(words);
    let all: Vec<&str> = split(&small).collect();
    let Some(first) = all.first() else {
        return false;
    };
    let harmless = |word: &str| {
        let mut beside = UNLESS.iter().filter(|(one, _)| same(one, word));
        beside.any(|(_, with)| with.split(' ').any(|one| all.contains(&one)))
    };
    let listed =
        |list: &str, word: &str| list.split(' ').any(|one| same(one, word)) && !harmless(word);
    let mut pairs = TOGETHER.split(',').map(str::split_whitespace);
    WORDS
        .iter()
        .any(|line| all.iter().any(|word| listed(line, word)))
        || listed(FIRST, first)
        || (all.len() == 1 && listed(ALONE, first))
        || (all.len() > 1 && listed(CANCELS, first))
        || pairs.any(|mut pair| pair.all(|word| all.iter().any(|one| same(one, word))))
        || WITHIN.split_whitespace().any(|part| small.contains(part))
}

/// Whether a button only agrees to what stands beside it, and that is final.
pub(super) fn agrees(name: &str, beside: &str) -> bool {
    agreed(name, beside, str::eq, always)
}

/// `last`: whether what stands there is final.
fn agreed(name: &str, beside: &str, same: Same, last: impl Fn(&str) -> bool) -> bool {
    const YES: &str = "yes ok okay continue proceed accept finish complete oui continuer accepter terminer sí si continuar aceptar ja weiter fortfahren akzeptieren sì continua accetta sim aceitar doorgaan accepteren tak dalej evet tamam devam да ок продолжить так продовжити نعم موافق متابعة 是 好 确定 確定 はい 예 네 확인";
    const SURE: &str = "sure sûr sûre vraiment seguro segura sicher wirklich sicuro sicura certeza zeker emin уверены впевнені متأكد";
    let (name, beside) = (small(name), small(beside));
    let listed = |list: &str, word: &str| list.split(' ').any(|one| same(one, word));
    split(&name).next().is_some()
        && split(&name).all(|word| listed(YES, word))
        && (last(&beside)
            || desktop::risky(&beside)
            || split(&beside).any(|word| listed(SURE, word)))
}

/// Whether opening an address does something for somebody who is signed in there, such as
/// `/delete/5` or `?do=send`. The words of a title in it do not: `/how-to-delete-your-account`.
pub(super) fn does(address: &str) -> bool {
    const VERBS: &str = "delete remove erase send buy pay purchase checkout publish submit unsubscribe confirm approve transfer deactivate cancel uninstall logout logoff signout signoff vote";
    const ASKED_FOR: [&str; 9] = [
        "q", "query", "search", "s", "k", "keyword", "keywords", "text", "title",
    ];
    let small = address.to_lowercase();
    // What a site is called says nothing.
    let inside = match small.split_once("://") {
        Some((_, rest)) => rest.find(['/', '?']).map_or("", |at| &rest[at..]),
        None => &small,
    };
    let (path, query) = inside.split_once('?').unwrap_or((inside, ""));
    let pairs = query.split('&').filter(|pair| {
        let key = pair.split('=').next().unwrap_or_default();
        !ASKED_FOR.contains(&key)
    });
    let verb = |word: &str| {
        let mut verbs = VERBS.split(' ');
        // As in deletePost.
        verbs.any(|verb| word == verb || (verb.len() > 5 && word.starts_with(verb)))
    };
    let mut parts = path
        .split(['/', '#'])
        .chain(pairs.flat_map(|p| p.split('=')));
    parts.any(|part| split(part).count() <= 3 && split(part).any(verb))
}

/// Whether a box is one to search in, so that Enter there only searches.
pub(super) fn searches(name: &str) -> bool {
    const BEGIN: &str = "search find filter recherch cherch trouv busc cerca suche finden zoek szukaj wyszuk hledat pesquis procur sök søg arama keres căut поиск искать найти пошук знайти αναζήτηση بحث البحث ابحث tìm";
    const WITHIN: [&str; 5] = ["搜", "検索", "검색", "חיפוש", "ค้นหา"];
    let small = small(name);
    split(&small).any(|word| BEGIN.split(' ').any(|begin| word.starts_with(begin)))
        || WITHIN.iter().any(|part| small.contains(part))
}

fn small(text: &str) -> String {
    // The Turkish İ leaves its dot behind.
    text.to_lowercase().replace('\u{307}', "")
}

fn split(text: &str) -> impl Iterator<Item = &str> {
    let words = text.split(|c: char| !c.is_alphanumeric());
    words.filter(|word| !word.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_sends_pays_deletes_or_signs_in_is_known_by_its_words() {
        for name in [
            "Send message",
            "SEND",
            "Buy now",
            "Pay $5.00",
            "Google Pay",
            "Place your order",
            "Order now",
            "Proceed to checkout",
            "Check out",
            "Start free trial",
            "Post",
            "Publish",
            "Reply",
            "Share",
            "Submit",
            "Confirm",
            "Upload file",
            "like this video",
            "Subscribe",
            "Call Sam",
            "Video call",
            "Join",
            "Delete",
            "Yes, delete it",
            "Empty trash",
            "Clear browsing data",
            "Don’t Save",
            "Discard changes",
            "Replace all",
            "Cancel subscription",
            "Close account",
            "Reset password",
            "Uninstall",
            "Sign in",
            "Log in",
            "Log out",
            "Continue with Google",
            "Create an account",
            "Allow",
            // French
            "Envoyer",
            "Passer la commande",
            "Valider",
            "S'abonner",
            "Se connecter",
            "Créer un compte",
            "Ne pas enregistrer",
            "Mettre à la corbeille",
            // Spanish
            "Comprar ahora",
            "Realizar pedido",
            "Suscribirse",
            "Iniciar sesión",
            "No guardar",
            // German
            "Löschen",
            "Zahlungspflichtig bestellen",
            "Antworten",
            "Anmelden",
            "Nicht speichern",
            // Italian, Portuguese, Dutch, Polish and Turkish
            "Invia",
            "Iscriviti",
            "Excluir",
            "Fazer pedido",
            "Verzenden",
            "Usuń",
            "SİL",
            "Satın al",
            // Russian, Ukrainian and Arabic
            "Отправить",
            "Видалити",
            "إرسال",
            "تسجيل الدخول",
            // Chinese, Japanese, Korean, Thai and Hindi
            "立即购买",
            "刪除",
            "送信する",
            "로그인",
            "ลบ",
            "हटाएं",
        ] {
            assert!(always(name), "{name}");
        }
        for name in [
            "Next",
            "Weiter",
            "Show more",
            "Close",
            "Cancel",
            "Save",
            "Search",
            "Page 2 of 10",
            "Add to cart",
            "Accept all",
            "Allow all cookies",
            "I agree",
            "Posts",
            "New post",
            "Books",
            "Orders",
            "Order history",
            "Order by price",
            "Sort order",
            "Payment methods",
            "Subscriptions",
            "Abonnements",
            "Mes commandes",
            "Bestellungen",
            "3 Antworten anzeigen",
            "Ordina per prezzo",
            "Comment ça marche",
            "Sent",
            "Deleted items",
            "Trash",
            "Upload date",
            "Reset zoom",
            "Remove filter",
            "Clear search",
            "Merge cells",
            "Command Palette",
            "Installation guide",
            "Public",
            "More like this",
            "Detalles del producto",
            "",
        ] {
            assert!(!always(name), "{name}");
        }
    }

    #[test]
    fn what_is_final_is_known_in_a_picture_also_where_it_was_read_wrong() {
        for (name, beside) in [
            ("Buy now", ""),
            ("8uy now", ""),
            ("De1ete", ""),
            ("lnstall", ""),
            ("Rernove", ""),
            ("5end", ""),
            ("VVithdraw", ""),
            ("P1ace 0rder", ""),
            // The space between two words is lost easily.
            ("Buynow", ""),
            ("0rdernow", ""),
            ("Placeorder", ""),
            ("Deletefile", ""),
            ("0K", "Delete a11?"),
            ("Yes", "Emptytrash"),
        ] {
            assert!(painted(name, beside), "{name} at {beside}");
        }
        for (name, beside) in [
            ("New game", ""),
            ("0ptions", ""),
            ("0K", ""),
            ("OK", "Your settings"),
            ("Bookmarks", ""),
            ("Connections", ""),
            ("Order history", ""),
            ("Snow", ""),
            ("---", ""),
        ] {
            assert!(!painted(name, beside), "{name} at {beside}");
        }
    }

    #[test]
    fn an_address_that_does_something_is_known_and_a_title_in_one_is_not() {
        for at in [
            "https://x.example/delete/5",
            "/account/delete",
            "https://x.example/?do=delete",
            "/post.php?id=4&action=deletePost",
            "/delete_post.php?id=4",
            "/cart/checkout",
            "/items/5/buy",
            "/logout",
            "https://x.example/unsubscribe?u=1",
        ] {
            assert!(does(at), "{at}");
        }
        for at in [
            "https://postgresql.org/docs/install",
            "https://send.example/",
            "https://pay.example",
            "/posts/1",
            "/how-to-delete-your-account",
            "/search?q=delete",
            "/watch?v=abc&t=5",
            "",
        ] {
            assert!(!does(at), "{at}");
        }
    }

    #[test]
    fn a_box_to_search_in_is_known_by_its_name() {
        for name in [
            "Search",
            "Search mail",
            "Find in page",
            "Filter by name",
            "Rechercher",
            "Buscar",
            "Suche",
            "Поиск",
            "بحث",
            "検索",
        ] {
            assert!(searches(name), "{name}");
        }
        for name in ["Your name", "Message", "Research notes", "To", ""] {
            assert!(!searches(name), "{name}");
        }
    }
}
