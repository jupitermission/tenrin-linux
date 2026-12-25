#include "reason.h"

#include <QNetworkReply>

QString plainReason(int httpStatus, int networkError)
{
    if (httpStatus == 404 || httpStatus == 410)
        return QStringLiteral("The station's address wasn't found. It may have moved: check the address on the station's own site.");
    if (httpStatus == 401 || httpStatus == 403)
        return QStringLiteral("The station refused to play here. Some stations play only in their own country, or need a sign-in.");
    if (httpStatus >= 500)
        return QStringLiteral("The station's server has a problem (it answered %1). Try again later.").arg(httpStatus);
    if (httpStatus >= 400)
        return QStringLiteral("The station answered with an error (%1).").arg(httpStatus);
    if (httpStatus > 0)
        return {};
    switch (QNetworkReply::NetworkError(networkError)) {
    case QNetworkReply::NoError:
    case QNetworkReply::OperationCanceledError: // stopped on purpose, once the answer came
        return {};
    case QNetworkReply::HostNotFoundError:
        return QStringLiteral("Couldn't find the station's server. Check the address, and that you're online.");
    case QNetworkReply::SslHandshakeFailedError:
    case QNetworkReply::TooManyRedirectsError:
    case QNetworkReply::InsecureRedirectError:
        return QStringLiteral("The station's server didn't connect safely, so Radio stopped.");
    default:
        return QStringLiteral("Couldn't reach the station's server. Check that you're online, or try again later.");
    }
}
