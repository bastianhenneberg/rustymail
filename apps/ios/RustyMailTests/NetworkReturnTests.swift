@testable import RustyMail
import Testing

struct NetworkReturnTests {
    /// What each report counts as, one after the other.
    private func returns(_ reports: [String?]) -> [Bool] {
        var change = NetworkChange()
        return reports.map { change.isReturn($0) }
    }

    @Test func theFirstReportIsNoReturn() {
        #expect(returns(["en0", "en0"]) == [false, false])
    }

    @Test func aNetworkAfterAGapAndAnotherNetworkAreOne() {
        #expect(returns(["en0", nil, "en0", "pdp_ip0"]) == [false, false, true, true])
    }

    @Test func startedWithoutANetwork() {
        #expect(returns([nil, "en0"]) == [false, true])
    }
}
