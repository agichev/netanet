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
    val followTitle: String,
    val followBody: String,
    val telegramLabel: String,
    val blueskyLabel: String,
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
            purposeTitle = "Privacy without accounts",
            purposeBody = "ISPs, ad networks, and open Wi-Fi hotspots routinely log what you visit and where you connect. Netanet encrypts your traffic through rotating relays so your browsing stays unlinkable to your real IP.",
            followTitle = "Stay updated",
            followBody = "Follow Netanet on Telegram or Bluesky for new releases, mirrors, and service updates.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "Доступ сквозь блокировки и ТСПУ",
            purposeBody = "В России провайдеры фильтруют сайты и протоколы через ТСПУ, а при ограничениях могут оставаться только «белые списки». Netanet автоматически подбирает живые замаскированные каналы, умеет подгружать их через зеркала и переводчики и не пускает в туннель российские банки, Госуслуги и маркетплейсы.",
            followTitle = "Следите за обновлениями",
            followBody = "Подпишитесь на канал в Telegram или Bluesky, чтобы первыми получать новые версии, зеркала и новости проекта.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "عبور از فیلترینگ و محدودیت شبکه ملی",
            purposeBody = "در ایران بسیاری از سرویس‌های جهانی، پیام‌رسان‌ها و سایت‌های خبری با فیلترینگ عمیق (DPI) مسدود می‌شوند. Netanet با پنهان‌کردن ترافیک در قالب ارتباطات عادی وب و تعویض خودکار مسیرها به شما کمک می‌کند به اینترنت آزاد و ناشناس متصل بمانید.",
            followTitle = "با خبر بمانید",
            followBody = "برای دریافت نسخه‌های جدید، آینه‌ها و اخبار پروژه، Netanet را در Telegram یا Bluesky دنبال کنید.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "穿越防火长城，隐藏真实流向",
            purposeBody = "在中国大陆，常规代理协议和境外网站经常被深度包检测识别或重置。Netanet 将流量伪装为普通 HTTPS 访问，自动切换可用中继与备用节点列表，减少连接中断并保护你的浏览隐私。",
            followTitle = "获取更新与动态",
            followBody = "关注我们的 Telegram 频道或 Bluesky 账号，及时获取新版本发布与镜像更新。",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "Erişim engellerine ve bant daraltmaya karşı",
            purposeBody = "Türkiye'de sosyal medya platformları, haber siteleri ve mesajlaşma uygulamaları zaman zaman engellenebiliyor veya yavaşlatılabiliyor. Netanet, bağlantınızı şifreli katmanlardan geçirerek DNS sızıntısını önler ve erişiminizi kesintisiz tutmanıza yardımcı olur.",
            followTitle = "Güncellemeleri takip edin",
            followBody = "Yeni sürümler, yedek kaynaklar ve duyurular için Telegram veya Bluesky üzerinden bizi takip edebilirsiniz.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "تجاوز حجب المكالمات والرقابة على الأخبار",
            purposeBody = "في عدة دول عربية تُحجب منصات الأخبار وتطبيقات الاتصال الصوتي أو تُراقب حركة الشبكة عبر مزوّد الخدمة. يشفّر Netanet جميع اتصالاتك ويخفي عنوان IP الحقيقي ويمنع تسرب استعلامات DNS.",
            followTitle = "تابع التحديثات",
            followBody = "اشترك في قناتنا على Telegram أو تابعنا على Bluesky للحصول على الإصدارات الجديدة والأخبار.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "Захист у відкритих мережах та анонімність",
            purposeBody = "В умовах перебоїв зі зв'язком і використання публічних Wi-Fi точок, мобільних роздач та резервних каналів важливо не розкривати своє розташування і трафік. Netanet шифрує всі запити та приховує реальну IP-адресу без реєстрації.",
            followTitle = "Стежте за оновленнями",
            followBody = "Підпишіться на канал у Telegram або Bluesky, щоб отримувати нові версії, дзеркала та новини проєкту.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "Бяспечны доступ праз блакіроўкі",
            purposeBody = "У Беларусі доступ да незалежных медыя, сацсетак і замежных сэрвісаў часта абмяжоўваецца, а сеткавы трафік фільтруецца. Netanet аўтаматычна шукае працоўныя зашыфраваныя маршруты і дапамагае захоўваць ананімнасць.",
            followTitle = "Сачыце за абнаўленнямі",
            followBody = "Падпішыцеся на канал у Telegram або Bluesky, каб атрымліваць новыя версіі, люстэркі і навіны праекта.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "Frente a bloqueos regionales y rastreo",
            purposeBody = "En países como Venezuela, Cuba y Nicaragua se bloquean medios y redes con frecuencia, mientras que en otros muchos operadores registran el historial DNS. Netanet cifra tu conexión, oculta tu IP y evita filtros a nivel de proveedor.",
            followTitle = "Mantente al día",
            followBody = "Síguenos en Telegram o Bluesky para recibir nuevas versiones, espejos y avisos del proyecto.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "ပိတ်ဆို့မှုများကြား လုံခြုံစွာ ဆက်သွယ်ရန်",
            purposeBody = "မြန်မာနိုင်ငံတွင် လူမှုကွန်ရက်များ၊ သတင်းစာမျက်နှာများနှင့် VPN ပရိုတိုကောအများအပြားကို ပိတ်ဆို့စစ်ဆေးနေသည်။ Netanet သည် သင့်အင်တာနက်လမ်းကြောင်းကို သာမန်ဝက်ဘ်ဆိုက်အဖြစ် ဖုံးကွယ်ကာ အလုပ်ဖြစ်သော လမ်းကြောင်းများကို အလိုအလျောက် ရွေးချယ်ပေးသည်။",
            followTitle = "အပ်ဒိတ်များ ရယူရန်",
            followBody = "ဗားရှင်းအသစ်များနှင့် သတင်းများကို သိရှိရန် Telegram သို့မဟုတ် Bluesky တွင် စောင့်ကြည့်နိုင်ပါသည်။",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
            purposeTitle = "Vượt chặn tin tức và bảo vệ DNS",
            purposeBody = "Tại Việt Nam, nhiều trang tin quốc tế, diễn đàn và một số dịch vụ mạng thường bị nhà mạng chặn bằng DNS hoặc lọc gói tin. Netanet đưa toàn bộ truy vấn DNS và lưu lượng qua đường hầm mã hóa để bạn truy cập an toàn và ẩn danh.",
            followTitle = "Theo dõi cập nhật",
            followBody = "Theo dõi Netanet trên Telegram hoặc Bluesky để nhận thông báo phiên bản mới và tin tức dự án.",
            telegramLabel = "Telegram",
            blueskyLabel = "Bluesky",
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
