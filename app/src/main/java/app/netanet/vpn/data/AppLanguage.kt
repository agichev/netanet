package app.netanet.vpn.data

import app.netanet.vpn.R
import java.util.Locale

data class LanguagePack(
    val code: String,
    val nativeName: String,
    val symbolRes: Int,
    val isRtl: Boolean = false,
    val continueLabel: String,
    val understoodLabel: String,
    val recommendedLabel: String,
    val purposeTitle: String,
    val purposeBody: String,
    val connectedLabel: String,
    val disconnectLabel: String,
    val tapToConnectHint: String
)

object AppLanguages {

    val all: List<LanguagePack> = listOf(
        LanguagePack(
            code = "en",
            nativeName = "English",
            symbolRes = R.drawable.sym_en,
            continueLabel = "Continue",
            understoodLabel = "Got it",
            recommendedLabel = "system",
            purposeTitle = "Open & private",
            purposeBody = "Netanet routes your traffic through encrypted relays to protect your privacy on public networks, keep your activity anonymous, and reach the open internet wherever access is restricted.",
            connectedLabel = "Connected",
            disconnectLabel = "Disconnect",
            tapToConnectHint = "Tap anywhere to connect"
        ),
        LanguagePack(
            code = "ru",
            nativeName = "Русский",
            symbolRes = R.drawable.sym_ru,
            continueLabel = "Продолжить",
            understoodLabel = "Понятно",
            recommendedLabel = "система",
            purposeTitle = "Свободный и приватный доступ",
            purposeBody = "Netanet помогает обходить блокировки и ограничения, скрывать трафик от провайдера и оставаться анонимным в сети — без слежки, лишних настроек и хранения логов.",
            connectedLabel = "Подключено",
            disconnectLabel = "Отключиться",
            tapToConnectHint = "Нажмите на экран, чтобы подключиться"
        ),
        LanguagePack(
            code = "fa",
            nativeName = "فارسی",
            symbolRes = R.drawable.sym_fa,
            isRtl = true,
            continueLabel = "ادامه",
            understoodLabel = "متوجه شدم",
            recommendedLabel = "سیستم",
            purposeTitle = "دسترسی آزاد و امن",
            purposeBody = "Netanet به شما کمک می‌کند محدودیت‌ها و فیلترینگ اینترنت را دور بزنید، هویت خود را ناشناس نگه دارید و با امنیت به منابع آزاد جهانی متصل شوید.",
            connectedLabel = "متصل شد",
            disconnectLabel = "قطع اتصال",
            tapToConnectHint = "برای اتصال روی صفحه بزنید"
        ),
        LanguagePack(
            code = "zh",
            nativeName = "中文",
            symbolRes = R.drawable.sym_zh,
            continueLabel = "继续",
            understoodLabel = "知道了",
            recommendedLabel = "系统",
            purposeTitle = "自由与隐私保护",
            purposeBody = "Netanet 通过加密中继帮助你突破网络封锁、隐藏真实访问轨迹并保护个人隐私，让你更安全地访问开放的互联网。",
            connectedLabel = "已连接",
            disconnectLabel = "断开连接",
            tapToConnectHint = "点击屏幕任意位置连接"
        ),
        LanguagePack(
            code = "tr",
            nativeName = "Türkçe",
            symbolRes = R.drawable.sym_tr,
            continueLabel = "Devam",
            understoodLabel = "Anladım",
            recommendedLabel = "sistem",
            purposeTitle = "Özgür ve gizli bağlantı",
            purposeBody = "Netanet, erişim engellerini aşmanıza, bağlantınızı şifreleyerek anonim kalmanıza ve ağ kısıtlamalarına takılmadan internete ulaşmanıza yardımcı olur.",
            connectedLabel = "Bağlandı",
            disconnectLabel = "Bağlantıyı kes",
            tapToConnectHint = "Bağlanmak için ekrana dokunun"
        ),
        LanguagePack(
            code = "ar",
            nativeName = "العربية",
            symbolRes = R.drawable.sym_ar,
            isRtl = true,
            continueLabel = "متابعة",
            understoodLabel = "فهمت",
            recommendedLabel = "النظام",
            purposeTitle = "وصول حر وخصوصية كاملة",
            purposeBody = "يساعدك Netanet على تجاوز حجب المواقع والرقابة الرقمية، وإخفاء نشاطك على الشبكة للحفاظ على خصوصيتك وهويتك أثناء التصفح.",
            connectedLabel = "متصل",
            disconnectLabel = "قطع الاتصال",
            tapToConnectHint = "اضغط في أي مكان للاتصال"
        ),
        LanguagePack(
            code = "uk",
            nativeName = "Українська",
            symbolRes = R.drawable.sym_uk,
            continueLabel = "Продовжити",
            understoodLabel = "Зрозуміло",
            recommendedLabel = "система",
            purposeTitle = "Безпека та анонімність",
            purposeBody = "Netanet шифрує трафік, захищає приватність у відкритих мережах та допомагає зберігати анонімний доступ до інформації без обмежень.",
            connectedLabel = "Підключено",
            disconnectLabel = "Відключитися",
            tapToConnectHint = "Торкніться екрана, щоб підключитися"
        ),
        LanguagePack(
            code = "be",
            nativeName = "Беларуская",
            symbolRes = R.drawable.sym_be,
            continueLabel = "Працягнуць",
            understoodLabel = "Зразумела",
            recommendedLabel = "сістэма",
            purposeTitle = "Свабодны і прыватны доступ",
            purposeBody = "Netanet дапамагае абыходзіць блакіроўкі і абмежаванні, шыфраваць злучэнне і захоўваць ананімнасць у сетцы без лішніх налад.",
            connectedLabel = "Падключана",
            disconnectLabel = "Адключыцца",
            tapToConnectHint = "Націсніце на экран, каб падключыцца"
        ),
        LanguagePack(
            code = "es",
            nativeName = "Español",
            symbolRes = R.drawable.sym_es,
            continueLabel = "Continuar",
            understoodLabel = "Entendido",
            recommendedLabel = "sistema",
            purposeTitle = "Acceso libre y privado",
            purposeBody = "Netanet protege tu privacidad mediante rutas cifradas, te ayuda a evitar bloqueos de red y mantiene tu navegación anónima en cualquier lugar.",
            connectedLabel = "Conectado",
            disconnectLabel = "Desconectar",
            tapToConnectHint = "Toca la pantalla para conectar"
        ),
        LanguagePack(
            code = "my",
            nativeName = "မြန်မာ",
            symbolRes = R.drawable.sym_my,
            continueLabel = "ဆက်လက်ရန်",
            understoodLabel = "နားလည်ပါပြီ",
            recommendedLabel = "စနစ်",
            purposeTitle = "လွတ်လပ်လုံခြုံသော ချိတ်ဆက်မှု",
            purposeBody = "Netanet သည် ကန့်သတ်ထားသော ဝက်ဘ်ဆိုက်များကို ကျော်လွှားရန်၊ သင်၏ ကိုယ်ရေးလုံခြုံမှုကို ကာကွယ်ရန်နှင့် အမည်မဖော်ဘဲ အင်တာနက်အသုံးပြုရန် ကူညီပေးသည်။",
            connectedLabel = "ချိတ်ဆက်ပြီး",
            disconnectLabel = "ဖြတ်တောက်ရန်",
            tapToConnectHint = "ချိတ်ဆက်ရန် မျက်နှာပြင်ကို နှိပ်ပါ"
        ),
        LanguagePack(
            code = "vi",
            nativeName = "Tiếng Việt",
            symbolRes = R.drawable.sym_vi,
            continueLabel = "Tiếp tục",
            understoodLabel = "Đã hiểu",
            recommendedLabel = "hệ thống",
            purposeTitle = "Truy cập tự do và riêng tư",
            purposeBody = "Netanet giúp vượt qua rào cản truy cập, mã hóa lưu lượng để bảo vệ quyền riêng tư và giữ ẩn danh khi kết nối internet.",
            connectedLabel = "Đã kết nối",
            disconnectLabel = "Ngắt kết nối",
            tapToConnectHint = "Chạm vào màn hình để kết nối"
        )
    )

    fun byCode(code: String): LanguagePack {
        return all.firstOrNull { it.code.equals(code, ignoreCase = true) } ?: all.first()
    }

    fun detectSystemLanguageCode(): String? {
        val sys = Locale.getDefault().language.lowercase(Locale.ROOT)
        return all.firstOrNull { it.code == sys }?.code
    }
}
