#!/usr/bin/perl
# A stand-in for the agent's `attach` in the tests of `drops`: a session
# whose program does nothing but write down what it is sent, byte for byte,
# in `typed` in the home folder. What is put in `say` there it prints, once;
# and it is told to end by a file `end`.
use strict; use warnings; use IO::Select;
binmode STDIN; binmode STDOUT;
exit 2 if ($ARGV[0] // '') ne 'attach';
my $home = $ENV{HOME};
sub frame { my ($kind, $body) = @_; syswrite STDOUT, $kind . pack('N', length $body) . $body }
sub take { my ($n, $all) = ($_[0], ''); while (length $all < $n) { sysread(STDIN, $all, $n - length $all, length $all) or exit 0 } $all }
syswrite STDOUT, "\x1eHEXCODE-AGENT-1\x1e\n";
my ($in, $at) = (IO::Select->new(\*STDIN), 0);
while (1) {
    if ($at && -e "$home/say" && rename "$home/say", "$home/said.$$") {
        open my $said, '<:raw', "$home/said.$$" or die;
        local $/; frame('O', <$said>);
    }
    if ($at && -e "$home/end") { unlink "$home/end"; frame('X', '{"code":1,"seen_out":true}'); exit 0 }
    next if !$in->can_read(0.01);
    my ($kind, $length) = unpack 'aN', take(5);
    my $body = $length ? take($length) : '';
    if ($kind eq 'H') {
        ($at) = $body =~ /"offset":(\d+)/;
        frame('W', qq({"offset":$at,"gap":false,"live_from":$at,"fresh":true,"sees_out":true}));
        $at = 1;
    }
    elsif ($kind eq 'I') { open my $typed, '>>:raw', "$home/typed" or die; syswrite $typed, $body }
    elsif ($kind eq 'G' && $body =~ /"ping":(\d+)/) { frame('G', qq({"pong":$1})) }
    elsif ($kind eq 'K') { frame('X', '{"code":0,"seen_out":true}'); exit 0 }
}
